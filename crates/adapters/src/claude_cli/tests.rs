//! Unit tests for the Claude CLI adapter, using a fake process runner.
#![allow(clippy::unnecessary_wraps)] // helpers mirror the runner's Result signature

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use shortwright_application::ports::{
    IdeaRequest, ScriptRequest, ScriptWriter, ScriptWriterError, WriterBrief,
};
use shortwright_domain::Locale;

use super::{ClaudeCliConfig, ClaudeCliScriptWriter};
use crate::process::{CommandRunner, Invocation, RunError, RunOutput};

/// Fake runner: returns queued results and records every invocation.
#[derive(Default)]
struct FakeRunner {
    responses: Mutex<VecDeque<Result<RunOutput, RunError>>>,
    calls: Mutex<Vec<Invocation>>,
}

impl FakeRunner {
    fn with(responses: Vec<Result<RunOutput, RunError>>) -> Self {
        Self {
            responses: Mutex::new(responses.into()),
            calls: Mutex::default(),
        }
    }

    fn calls(&self) -> Vec<Invocation> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl CommandRunner for FakeRunner {
    async fn run(&self, invocation: &Invocation) -> Result<RunOutput, RunError> {
        self.calls.lock().unwrap().push(invocation.clone());
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected extra invocation")
    }
}

fn ok_stdout(envelope: &Value) -> Result<RunOutput, RunError> {
    Ok(RunOutput {
        success: true,
        stdout: envelope.to_string(),
        stderr: String::new(),
    })
}

fn envelope_with_structured(payload: &Value, cost: f64) -> Value {
    json!({
        "type": "result",
        "is_error": false,
        "result": payload.to_string(),
        "structured_output": payload,
        "total_cost_usd": cost,
        "duration_ms": 1500
    })
}

fn valid_script_payload() -> Value {
    json!({
        "hook": "Em 2005, o Grêmio jogou com sete homens e subiu.",
        "scenes": [
            { "kind": "TitleCard", "narration": "A Batalha dos Aflitos.", "visual_query": "Estádio dos Aflitos Recife" },
            { "kind": "Photo", "narration": "Quatro expulsões e um pênalti contra.", "visual_query": "Grêmio Náutico 2005" }
        ],
        "sources": [
            { "url": "https://pt.wikipedia.org/wiki/Batalha_dos_Aflitos", "title": "Wikipedia" }
        ]
    })
}

fn config() -> ClaudeCliConfig {
    // Any existing directory works as a config dir for the fake runner.
    let mut c = ClaudeCliConfig::new(std::env::temp_dir());
    c.binary = "claude".into();
    c
}

fn brief() -> WriterBrief {
    WriterBrief {
        channel_name: "Histórias do Futebol".into(),
        locale: Locale::parse("pt-BR").unwrap(),
        niche_instructions: "Tom de contador de histórias.".into(),
    }
}

fn script_request() -> ScriptRequest {
    ScriptRequest {
        brief: brief(),
        idea_title: "A Batalha dos Aflitos".into(),
        max_duration: Duration::from_secs(60),
        scene_kinds: vec!["TitleCard".into(), "Photo".into()],
    }
}

fn arg_after<'a>(call: &'a Invocation, flag: &str) -> Option<&'a str> {
    call.args
        .iter()
        .position(|a| a == flag)
        .and_then(|i| call.args.get(i + 1))
        .map(String::as_str)
}

#[tokio::test]
async fn runs_cli_with_explicit_config_dir_and_structured_output_flags() {
    let runner = FakeRunner::with(vec![ok_stdout(&envelope_with_structured(
        &valid_script_payload(),
        0.1,
    ))]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);

    writer.write_script(&script_request()).await.unwrap();

    let calls = writer.runner.calls();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert_eq!(call.program, std::path::PathBuf::from("claude"));
    assert!(call.env.contains(&(
        "CLAUDE_CONFIG_DIR".into(),
        std::env::temp_dir().to_string_lossy().into_owned()
    )));
    assert!(
        arg_after(call, "-p")
            .unwrap()
            .contains("A Batalha dos Aflitos")
    );
    assert_eq!(arg_after(call, "--output-format"), Some("json"));
    assert!(
        arg_after(call, "--json-schema")
            .unwrap()
            .contains("\"TitleCard\"")
    );
    assert_eq!(
        arg_after(call, "--allowedTools"),
        Some("WebSearch,WebFetch")
    );
    assert!(call.args.contains(&"--no-session-persistence".into()));
    assert!(call.args.contains(&"--strict-mcp-config".into()));
}

#[tokio::test]
async fn maps_structured_output_into_a_domain_script_with_usage() {
    let runner = FakeRunner::with(vec![ok_stdout(&envelope_with_structured(
        &valid_script_payload(),
        0.25,
    ))]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);

    let written = writer.write_script(&script_request()).await.unwrap();

    assert_eq!(
        written.value.hook(),
        "Em 2005, o Grêmio jogou com sete homens e subiu."
    );
    assert_eq!(written.value.scenes().len(), 2);
    assert_eq!(written.value.scenes()[1].kind.as_str(), "Photo");
    assert_eq!(
        written.value.scenes()[1].visual_query,
        "Grêmio Náutico 2005"
    );
    assert_eq!(
        written.value.sources()[0].url.as_str(),
        "https://pt.wikipedia.org/wiki/Batalha_dos_Aflitos"
    );
    assert!((written.usage.cost_usd - 0.25).abs() < f64::EPSILON);
    assert_eq!(written.usage.duration, Duration::from_millis(1500));
    assert_eq!(written.usage.attempts, 1);
}

#[tokio::test]
async fn falls_back_to_fenced_json_in_result_when_structured_output_is_missing() {
    let fenced = format!("```json\n{}\n```", valid_script_payload());
    let runner = FakeRunner::with(vec![ok_stdout(&json!({
        "is_error": false,
        "result": fenced,
        "total_cost_usd": 0.1,
        "duration_ms": 10
    }))]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);

    let written = writer.write_script(&script_request()).await.unwrap();
    assert_eq!(written.value.scenes().len(), 2);
}

#[tokio::test]
async fn retries_with_the_validation_error_and_sums_usage() {
    let mut bad = valid_script_payload();
    bad["sources"][0]["url"] = json!("not-a-url");
    let runner = FakeRunner::with(vec![
        ok_stdout(&envelope_with_structured(&bad, 0.1)),
        ok_stdout(&envelope_with_structured(&valid_script_payload(), 0.2)),
    ]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);

    let written = writer.write_script(&script_request()).await.unwrap();

    let calls = writer.runner.calls();
    assert_eq!(calls.len(), 2);
    let retry_prompt = arg_after(&calls[1], "-p").unwrap();
    assert!(retry_prompt.contains("previous answer was rejected"));
    assert!(retry_prompt.contains("not-a-url"));
    assert_eq!(written.usage.attempts, 2);
    assert!((written.usage.cost_usd - 0.3).abs() < 1e-9);
}

#[tokio::test]
async fn gives_up_after_max_attempts_with_invalid_output() {
    let mut bad = valid_script_payload();
    bad["sources"] = json!([]);
    let runner = FakeRunner::with(vec![
        ok_stdout(&envelope_with_structured(&bad, 0.1)),
        ok_stdout(&envelope_with_structured(&bad, 0.1)),
    ]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);

    let err = writer.write_script(&script_request()).await.unwrap_err();
    assert!(matches!(
        err,
        ScriptWriterError::InvalidOutput { attempts: 2, .. }
    ));
}

#[tokio::test]
async fn rejects_scene_kinds_outside_the_catalog() {
    let mut bad = valid_script_payload();
    bad["scenes"][0]["kind"] = json!("TacticalBoard");
    let runner = FakeRunner::with(vec![
        ok_stdout(&envelope_with_structured(&bad, 0.1)),
        ok_stdout(&envelope_with_structured(&valid_script_payload(), 0.1)),
    ]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);

    writer.write_script(&script_request()).await.unwrap();
    let retry_prompt = writer.runner.calls()[1].args.join(" ");
    assert!(retry_prompt.contains("TacticalBoard"));
}

#[tokio::test]
async fn rejects_scripts_longer_than_the_limit() {
    let mut long = valid_script_payload();
    long["scenes"][0]["narration"] = json!("palavra ".repeat(200));
    let runner = FakeRunner::with(vec![
        ok_stdout(&envelope_with_structured(&long, 0.1)),
        ok_stdout(&envelope_with_structured(&valid_script_payload(), 0.1)),
    ]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);

    writer.write_script(&script_request()).await.unwrap();
    let retry_prompt = writer.runner.calls()[1].args.join(" ");
    assert!(retry_prompt.contains("too long"));
}

#[tokio::test]
async fn not_logged_in_is_reported_as_unavailable_without_retrying() {
    let runner = FakeRunner::with(vec![ok_stdout(&json!({
        "is_error": true,
        "result": "Not logged in · Please run /login"
    }))]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);

    let err = writer.write_script(&script_request()).await.unwrap_err();
    assert!(matches!(err, ScriptWriterError::Unavailable(m) if m.contains("Not logged in")));
    assert_eq!(writer.runner.calls().len(), 1);
}

#[tokio::test]
async fn provider_error_is_reported_as_failed() {
    let runner = FakeRunner::with(vec![ok_stdout(&json!({
        "is_error": true,
        "result": "API Error: 529 overloaded"
    }))]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);

    let err = writer.write_script(&script_request()).await.unwrap_err();
    assert!(matches!(err, ScriptWriterError::Failed(m) if m.contains("529")));
}

#[tokio::test]
async fn missing_config_dir_is_unavailable_and_never_runs_the_cli() {
    let mut c = config();
    c.config_dir = "/definitely/not/here/.claude-pessoal".into();
    let writer = ClaudeCliScriptWriter::with_runner(c, FakeRunner::default());

    let err = writer.write_script(&script_request()).await.unwrap_err();
    assert!(matches!(err, ScriptWriterError::Unavailable(m) if m.contains(".claude-pessoal")));
    assert_eq!(writer.runner.calls(), Vec::<Invocation>::new());
}

#[tokio::test]
async fn missing_binary_is_unavailable() {
    let runner = FakeRunner::with(vec![Err(RunError::NotFound("claude".into()))]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);

    let err = writer.write_script(&script_request()).await.unwrap_err();
    assert!(matches!(err, ScriptWriterError::Unavailable(_)));
}

#[tokio::test]
async fn timeout_is_reported_as_timeout() {
    let runner = FakeRunner::with(vec![Err(RunError::Timeout(Duration::from_secs(300)))]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);

    let err = writer.write_script(&script_request()).await.unwrap_err();
    assert_eq!(err, ScriptWriterError::Timeout(Duration::from_secs(300)));
}

#[tokio::test]
async fn non_json_stdout_is_failed_with_stderr_context() {
    let runner = FakeRunner::with(vec![Ok(RunOutput {
        success: false,
        stdout: String::new(),
        stderr: "error: unknown option '--json-schema'".into(),
    })]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);

    let err = writer.write_script(&script_request()).await.unwrap_err();
    assert!(matches!(err, ScriptWriterError::Failed(m) if m.contains("unknown option")));
}

#[tokio::test]
async fn suggest_ideas_sends_avoid_list_and_maps_suggestions() {
    let payload = json!({ "ideas": [
        { "title": "O Maracanaço", "angle": "200 mil pessoas em silêncio." },
        { "title": "A Mão de Deus", "angle": "O gol mais sujo e o mais genial." }
    ]});
    let runner = FakeRunner::with(vec![ok_stdout(&envelope_with_structured(&payload, 0.05))]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);
    let request = IdeaRequest {
        brief: brief(),
        count: 2,
        avoid: vec!["A Batalha dos Aflitos".into()],
    };

    let written = writer.suggest_ideas(&request).await.unwrap();

    assert_eq!(written.value.len(), 2);
    assert_eq!(written.value[0].title, "O Maracanaço");
    let call = &writer.runner.calls()[0];
    assert!(
        arg_after(call, "-p")
            .unwrap()
            .contains("- A Batalha dos Aflitos")
    );
    assert!(
        arg_after(call, "--json-schema")
            .unwrap()
            .contains("\"angle\"")
    );
    // Idea suggestions don't need tools: no web access requested.
    assert_eq!(arg_after(call, "--allowedTools"), None);
}

#[tokio::test]
async fn suggest_ideas_drops_blank_titles() {
    let payload = json!({ "ideas": [
        { "title": "  ", "angle": "x" },
        { "title": "O Maracanaço", "angle": "y" }
    ]});
    let runner = FakeRunner::with(vec![ok_stdout(&envelope_with_structured(&payload, 0.05))]);
    let writer = ClaudeCliScriptWriter::with_runner(config(), runner);
    let request = IdeaRequest {
        brief: brief(),
        count: 2,
        avoid: vec![],
    };

    let written = writer.suggest_ideas(&request).await.unwrap();
    assert_eq!(written.value.len(), 1);
}

/// Hits the real CLI with the personal profile. Run manually:
/// `cargo test -p shortwright-adapters -- --ignored real_cli`
#[tokio::test]
#[ignore = "calls the real claude CLI and consumes subscription usage"]
async fn real_cli_writes_a_valid_script() {
    let home = std::env::var("HOME").unwrap();
    let mut c = ClaudeCliConfig::new(format!("{home}/.claude-pessoal"));
    c.timeout = Duration::from_secs(600);
    let writer = ClaudeCliScriptWriter::new(c);

    let written = writer.write_script(&script_request()).await.unwrap();
    println!("{:#?}", written.value);
    println!("usage: {:?}", written.usage);
    assert_ne!(written.value.sources().len(), 0);
}
