//! [`VideoRenderer`] adapter that runs the Remotion project in
//! `packages/renderer` through its CLI.
//!
//! Remotion can only read files from its "public dir", so each render stages
//! the audio and images in a folder next to the output, writes the
//! composition props as JSON, and passes both with `--public-dir`/`--props`.
//! The staging folder is removed after a successful render and kept after a
//! failure, so it can be inspected.

use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use shortwright_application::ports::{RenderError, RenderRequest, VideoRenderer};

use crate::process::{CommandRunner, Invocation, RunError, TokioCommandRunner};

#[cfg(test)]
mod tests;

const COMPOSITION: &str = "Short";
const ENTRY_POINT: &str = "src/index.ts";
const AUDIO_NAME: &str = "audio.mp3";
const PROPS_NAME: &str = "props.json";
/// The installed Google Chrome. Remotion's own headless Chrome hangs on some
/// macOS versions, so we prefer this one when it exists.
const SYSTEM_CHROME: &str = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";

#[derive(Debug, Clone)]
pub struct RemotionConfig {
    /// The `packages/renderer` folder (with `node_modules` installed).
    pub project_dir: PathBuf,
    /// Browser used to draw frames; `None` lets Remotion use its own.
    pub browser_executable: Option<PathBuf>,
    pub timeout: Duration,
}

impl RemotionConfig {
    pub fn new(project_dir: impl Into<PathBuf>) -> Self {
        let chrome = PathBuf::from(SYSTEM_CHROME);
        Self {
            project_dir: project_dir.into(),
            browser_executable: chrome.exists().then_some(chrome),
            timeout: Duration::from_mins(15),
        }
    }
}

pub struct RemotionRenderer<R = TokioCommandRunner> {
    config: RemotionConfig,
    runner: R,
}

impl RemotionRenderer<TokioCommandRunner> {
    pub fn new(config: RemotionConfig) -> Self {
        Self::with_runner(config, TokioCommandRunner)
    }
}

impl<R: CommandRunner> RemotionRenderer<R> {
    pub fn with_runner(config: RemotionConfig, runner: R) -> Self {
        Self { config, runner }
    }

    fn invocation(&self, output: &Path, props: &Path, public_dir: &Path) -> Invocation {
        let mut args = vec![
            "render".to_owned(),
            ENTRY_POINT.to_owned(),
            COMPOSITION.to_owned(),
            path_arg(output),
            "--props".to_owned(),
            path_arg(props),
            "--public-dir".to_owned(),
            path_arg(public_dir),
            "--log".to_owned(),
            "error".to_owned(),
        ];
        if let Some(browser) = &self.config.browser_executable {
            args.push("--browser-executable".to_owned());
            args.push(path_arg(browser));
        }
        Invocation {
            program: self.config.project_dir.join("node_modules/.bin/remotion"),
            args,
            env: Vec::new(),
            cwd: Some(self.config.project_dir.clone()),
            timeout: self.config.timeout,
        }
    }
}

#[async_trait]
impl<R: CommandRunner> VideoRenderer for RemotionRenderer<R> {
    async fn render(&self, request: &RenderRequest) -> Result<(), RenderError> {
        validate(request)?;
        let stage = staging_dir(&request.output);
        let image_names = stage_files(request, &stage)
            .await
            .map_err(|e| RenderError::Failed(format!("could not stage files: {e}")))?;
        let props_path = stage.join(PROPS_NAME);
        tokio::fs::write(&props_path, props(request, &image_names).to_string())
            .await
            .map_err(|e| RenderError::Failed(format!("could not write props: {e}")))?;

        let invocation = self.invocation(&request.output, &props_path, &stage);
        let output = self.runner.run(&invocation).await.map_err(|e| match e {
            RunError::NotFound(_) => RenderError::Unavailable(format!(
                "Remotion is not installed in {}; run `pnpm install` there",
                self.config.project_dir.display()
            )),
            RunError::Timeout(after) => RenderError::Timeout(after),
            RunError::Io(reason) => RenderError::Failed(reason),
        })?;
        if !output.success {
            return Err(RenderError::Failed(format!(
                "{} (staged files kept in {})",
                last_lines(&output.stderr, 5),
                stage.display()
            )));
        }
        if !request.output.exists() {
            return Err(RenderError::Failed(format!(
                "Remotion exited successfully but {} was not written",
                request.output.display()
            )));
        }
        // Best effort: a leftover staging folder is harmless.
        let _ = tokio::fs::remove_dir_all(&stage).await;
        Ok(())
    }
}

fn validate(request: &RenderRequest) -> Result<(), RenderError> {
    if request.duration.is_zero() {
        return Err(RenderError::InvalidInput("duration is zero".to_owned()));
    }
    if request.scenes.is_empty() {
        return Err(RenderError::InvalidInput("there are no scenes".to_owned()));
    }
    let missing = std::iter::once(&request.audio)
        .chain(request.scenes.iter().filter_map(|s| s.image.as_ref()))
        .find(|path| !path.is_file());
    if let Some(path) = missing {
        return Err(RenderError::InvalidInput(format!(
            "file not found: {}",
            path.display()
        )));
    }
    Ok(())
}

/// `out/short.mp4` → `out/short.mp4.assets/`.
fn staging_dir(output: &Path) -> PathBuf {
    let mut name = output.file_name().unwrap_or_default().to_os_string();
    name.push(".assets");
    output.with_file_name(name)
}

/// Copies audio and images into the staging dir. Returns each scene's image
/// name inside it (`scene-0.jpg`), or `None` for text-only scenes.
async fn stage_files(
    request: &RenderRequest,
    stage: &Path,
) -> std::io::Result<Vec<Option<String>>> {
    tokio::fs::create_dir_all(stage).await?;
    tokio::fs::copy(&request.audio, stage.join(AUDIO_NAME)).await?;
    let mut names = Vec::with_capacity(request.scenes.len());
    for (index, scene) in request.scenes.iter().enumerate() {
        let Some(image) = &scene.image else {
            names.push(None);
            continue;
        };
        let extension = image.extension().and_then(|e| e.to_str()).unwrap_or("jpg");
        let name = format!("scene-{index}.{extension}");
        tokio::fs::copy(image, stage.join(&name)).await?;
        names.push(Some(name));
    }
    Ok(names)
}

/// The `ShortProps` JSON the composition expects (see `packages/renderer/src/props.ts`).
fn props(request: &RenderRequest, image_names: &[Option<String>]) -> Value {
    let scenes: Vec<Value> = request
        .scenes
        .iter()
        .zip(image_names)
        .map(|(scene, image)| {
            json!({
                "kind": scene.kind,
                "start": scene.start.as_secs_f64(),
                "end": scene.end.as_secs_f64(),
                "image": image,
            })
        })
        .collect();
    let words: Vec<Value> = request
        .words
        .iter()
        .map(|w| {
            json!({
                "text": w.text,
                "start": w.start.as_secs_f64(),
                "end": w.end.as_secs_f64(),
            })
        })
        .collect();
    json!({
        "audio": AUDIO_NAME,
        "durationSeconds": request.duration.as_secs_f64(),
        "scenes": scenes,
        "words": words,
    })
}

fn path_arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn last_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = lines.len().saturating_sub(count);
    let tail = lines[start..].join("\n");
    if tail.is_empty() {
        "Remotion failed without an error message".to_owned()
    } else {
        tail
    }
}
