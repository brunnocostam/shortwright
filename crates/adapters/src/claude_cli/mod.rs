//! `ScriptWriter` adapter backed by the Claude Code CLI (`claude -p`).
//!
//! Runs the CLI non-interactively with an explicit `CLAUDE_CONFIG_DIR`, so the
//! account used is always the one the user configured (never a silent fallback
//! to the default profile). Output is constrained with `--json-schema`, then
//! validated against domain rules; invalid answers are retried with the
//! validation error appended to the prompt.

mod dto;
mod prompt;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use shortwright_application::ports::{
    IdeaRequest, IdeaSuggestion, ScriptRequest, ScriptWriter, ScriptWriterError, Usage, Written,
};
use shortwright_domain::{Scene, SceneKind, Script, Source, SourceUrl};

use self::dto::{Envelope, IdeasPayload, ScriptPayload};
use crate::process::{CommandRunner, Invocation, RunError, RunOutput, TokioCommandRunner};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeCliConfig {
    /// Path or name of the `claude` executable.
    pub binary: PathBuf,
    /// Value for `CLAUDE_CONFIG_DIR` (e.g. `~/.claude-pessoal`). Required:
    /// the adapter refuses to run without an existing directory.
    pub config_dir: PathBuf,
    pub timeout: Duration,
    /// Total attempts per request, including retries after invalid output.
    pub max_attempts: u32,
    pub model: Option<String>,
}

impl ClaudeCliConfig {
    pub fn new(config_dir: impl Into<PathBuf>) -> Self {
        Self {
            binary: PathBuf::from("claude"),
            config_dir: config_dir.into(),
            timeout: Duration::from_secs(300),
            max_attempts: 2,
            model: None,
        }
    }
}

pub struct ClaudeCliScriptWriter<R = TokioCommandRunner> {
    config: ClaudeCliConfig,
    runner: R,
}

impl ClaudeCliScriptWriter<TokioCommandRunner> {
    pub fn new(config: ClaudeCliConfig) -> Self {
        Self::with_runner(config, TokioCommandRunner)
    }
}

/// Result of one CLI call: the payload (or why it couldn't be read) plus usage.
struct Attempt {
    payload: Result<Value, String>,
    usage: Usage,
}

impl<R: CommandRunner> ClaudeCliScriptWriter<R> {
    pub fn with_runner(config: ClaudeCliConfig, runner: R) -> Self {
        Self { config, runner }
    }

    fn ensure_config_dir(&self) -> Result<(), ScriptWriterError> {
        if self.config.config_dir.is_dir() {
            Ok(())
        } else {
            Err(ScriptWriterError::Unavailable(format!(
                "Claude profile folder {} was not found. Set it in Settings \
                 (for example ~/.claude-pessoal).",
                self.config.config_dir.display()
            )))
        }
    }

    fn invocation(&self, prompt: String, schema: &Value, allow_web: bool) -> Invocation {
        let mut args = vec![
            "-p".to_owned(),
            prompt,
            "--output-format".to_owned(),
            "json".to_owned(),
            "--json-schema".to_owned(),
            schema.to_string(),
            "--no-session-persistence".to_owned(),
            "--strict-mcp-config".to_owned(),
        ];
        if allow_web {
            args.extend(["--allowedTools".to_owned(), "WebSearch,WebFetch".to_owned()]);
        }
        if let Some(model) = &self.config.model {
            args.extend(["--model".to_owned(), model.clone()]);
        }
        Invocation {
            program: self.config.binary.clone(),
            args,
            env: vec![(
                "CLAUDE_CONFIG_DIR".to_owned(),
                self.config.config_dir.to_string_lossy().into_owned(),
            )],
            cwd: None,
            timeout: self.config.timeout,
        }
    }

    /// Runs the CLI once. Infrastructure problems are returned as errors;
    /// an unreadable answer is returned inside the [`Attempt`] so it can be retried.
    async fn call(&self, invocation: &Invocation) -> Result<Attempt, ScriptWriterError> {
        let output = self.runner.run(invocation).await.map_err(|e| match e {
            RunError::NotFound(program) => ScriptWriterError::Unavailable(format!(
                "Claude CLI not found ({}). Install Claude Code and make sure \
                 `claude` is on your PATH.",
                program.display()
            )),
            RunError::Timeout(after) => ScriptWriterError::Timeout(after),
            RunError::Io(message) => ScriptWriterError::Failed(message),
        })?;

        let envelope: Envelope = serde_json::from_str(output.stdout.trim()).map_err(|_| {
            ScriptWriterError::Failed(format!(
                "unexpected Claude CLI output: {}",
                summarize(&output)
            ))
        })?;

        if envelope.is_error {
            let message = envelope
                .result
                .unwrap_or_else(|| "unknown error".to_owned());
            return Err(if looks_like_auth_problem(&message) {
                ScriptWriterError::Unavailable(message)
            } else {
                ScriptWriterError::Failed(message)
            });
        }

        let usage = Usage {
            cost_usd: envelope.total_cost_usd.unwrap_or_default(),
            duration: Duration::from_millis(envelope.duration_ms.unwrap_or_default()),
            attempts: 1,
        };
        let payload = match envelope.structured_output {
            Some(value) => Ok(value),
            None => parse_result_text(envelope.result.as_deref().unwrap_or_default()),
        };
        Ok(Attempt { payload, usage })
    }

    /// Calls the CLI until `validate` accepts the payload or attempts run out.
    /// Each retry gets the previous rejection reason so the model can fix it.
    async fn run_with_retries<T>(
        &self,
        build: impl Fn(Option<&str>) -> Invocation + Send + Sync,
        validate: impl Fn(Value) -> Result<T, String> + Send + Sync,
    ) -> Result<Written<T>, ScriptWriterError> {
        let mut total = Usage::default();
        let mut last_error: Option<String> = None;

        for _ in 0..self.config.max_attempts.max(1) {
            let invocation = build(last_error.as_deref());
            let attempt = self.call(&invocation).await?;
            total.cost_usd += attempt.usage.cost_usd;
            total.duration += attempt.usage.duration;
            total.attempts += 1;

            match attempt.payload.and_then(&validate) {
                Ok(value) => {
                    return Ok(Written {
                        value,
                        usage: total,
                    });
                }
                Err(reason) => last_error = Some(reason),
            }
        }

        Err(ScriptWriterError::InvalidOutput {
            attempts: total.attempts,
            reason: last_error.unwrap_or_default(),
        })
    }
}

/// Converts the writer's payload into a domain [`Script`], enforcing the rules
/// the JSON Schema can't express (valid URLs, catalog, duration).
fn to_script(value: Value, request: &ScriptRequest) -> Result<Script, String> {
    let payload: ScriptPayload = serde_json::from_value(value)
        .map_err(|e| format!("the answer does not match the schema: {e}"))?;

    let scenes = payload
        .scenes
        .into_iter()
        .map(|scene| {
            if !request.scene_kinds.contains(&scene.kind) {
                return Err(format!(
                    "scene kind \"{}\" is not allowed; use only: {}",
                    scene.kind,
                    request.scene_kinds.join(", ")
                ));
            }
            Ok(Scene {
                kind: SceneKind::new(scene.kind).map_err(|e| e.to_string())?,
                narration: scene.narration,
                visual_query: scene.visual_query,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    let sources = payload
        .sources
        .into_iter()
        .map(|source| {
            Ok(Source {
                url: SourceUrl::parse(source.url).map_err(|e| e.to_string())?,
                title: source.title,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    if sources.is_empty() {
        return Err("at least one source URL is required".to_owned());
    }

    let script = Script::new(payload.hook, scenes, sources).map_err(|e| e.to_string())?;
    let estimated = script.estimated_duration();
    if estimated > request.max_duration {
        return Err(format!(
            "the script is too long: about {}s of narration, the limit is {}s",
            estimated.as_secs(),
            request.max_duration.as_secs()
        ));
    }
    Ok(script)
}

fn to_ideas(value: Value) -> Result<Vec<IdeaSuggestion>, String> {
    let payload: IdeasPayload = serde_json::from_value(value)
        .map_err(|e| format!("the answer does not match the schema: {e}"))?;
    let ideas: Vec<IdeaSuggestion> = payload
        .ideas
        .into_iter()
        .filter(|idea| !idea.title.trim().is_empty())
        .map(|idea| IdeaSuggestion {
            title: idea.title.trim().to_owned(),
            angle: idea.angle.trim().to_owned(),
        })
        .collect();
    if ideas.is_empty() {
        return Err("no ideas were returned".to_owned());
    }
    Ok(ideas)
}

/// Parses JSON from the plain-text result, tolerating Markdown code fences.
fn parse_result_text(text: &str) -> Result<Value, String> {
    let trimmed = text.trim();
    let unfenced = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .and_then(|rest| rest.strip_suffix("```"))
        .unwrap_or(trimmed);
    serde_json::from_str(unfenced.trim()).map_err(|_| "the answer is not valid JSON".to_owned())
}

fn looks_like_auth_problem(message: &str) -> bool {
    let lower = message.to_lowercase();
    [
        "not logged in",
        "/login",
        "invalid api key",
        "authentication",
        "oauth token",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Short, single-line context for error messages (stderr first).
fn summarize(output: &RunOutput) -> String {
    let source = if output.stderr.trim().is_empty() {
        &output.stdout
    } else {
        &output.stderr
    };
    let line = source.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(300).collect()
}

#[async_trait]
impl<R: CommandRunner> ScriptWriter for ClaudeCliScriptWriter<R> {
    async fn suggest_ideas(
        &self,
        request: &IdeaRequest,
    ) -> Result<Written<Vec<IdeaSuggestion>>, ScriptWriterError> {
        self.ensure_config_dir()?;
        let schema = prompt::ideas_schema();
        self.run_with_retries(
            |_| self.invocation(prompt::ideas_prompt(request), &schema, false),
            to_ideas,
        )
        .await
    }

    async fn write_script(
        &self,
        request: &ScriptRequest,
    ) -> Result<Written<Script>, ScriptWriterError> {
        self.ensure_config_dir()?;
        let schema = prompt::script_schema(&request.scene_kinds);
        self.run_with_retries(
            |previous_error| {
                self.invocation(
                    prompt::script_prompt(request, previous_error),
                    &schema,
                    true,
                )
            },
            |value| to_script(value, request),
        )
        .await
    }
}
