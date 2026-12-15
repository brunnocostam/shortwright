//! Unit tests for the Remotion renderer, using a fake process runner and
//! real temporary files (staging is plain file I/O, cheap to test for real).
#![allow(clippy::unnecessary_wraps)] // helpers mirror the runner's Result signature

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;
use shortwright_application::ports::{
    RenderError, RenderRequest, RenderScene, VideoRenderer, WordTiming,
};
use tempfile::TempDir;

use super::{RemotionConfig, RemotionRenderer, props, staging_dir};
use crate::process::{RunError, RunOutput};
use crate::test_support::FakeRunner;

const PROJECT: &str = "/opt/shortwright/renderer";

struct Fixture {
    dir: TempDir,
    request: RenderRequest,
}

impl Fixture {
    /// Audio + one photo scene + one text-only scene, all files present.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("narration.mp3");
        let image = dir.path().join("photo.png");
        std::fs::write(&audio, b"mp3").unwrap();
        std::fs::write(&image, b"png").unwrap();
        let request = RenderRequest {
            audio,
            duration: Duration::from_millis(4_500),
            scenes: vec![
                scene("TitleCard", 0, 2_000, None),
                scene("Photo", 2_000, 4_500, Some(image)),
            ],
            words: vec![WordTiming {
                text: "Aflitos".into(),
                start: Duration::from_millis(2_100),
                end: Duration::from_millis(2_600),
            }],
            output: dir.path().join("out").join("short.mp4"),
        };
        std::fs::create_dir_all(request.output.parent().unwrap()).unwrap();
        Self { dir, request }
    }

    /// What Remotion would do on success.
    fn write_output(&self) {
        std::fs::write(&self.request.output, b"mp4").unwrap();
    }
}

fn scene(kind: &str, start_ms: u64, end_ms: u64, image: Option<PathBuf>) -> RenderScene {
    RenderScene {
        kind: kind.into(),
        start: Duration::from_millis(start_ms),
        end: Duration::from_millis(end_ms),
        image,
    }
}

fn config(browser: Option<&str>) -> RemotionConfig {
    RemotionConfig {
        project_dir: PROJECT.into(),
        browser_executable: browser.map(PathBuf::from),
        timeout: Duration::from_secs(60),
    }
}

fn renderer(runner: FakeRunner, browser: Option<&str>) -> RemotionRenderer<FakeRunner> {
    RemotionRenderer::with_runner(config(browser), runner)
}

fn success() -> Result<RunOutput, RunError> {
    Ok(RunOutput {
        success: true,
        stdout: String::new(),
        stderr: String::new(),
    })
}

fn path(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

#[tokio::test]
async fn runs_the_remotion_cli_from_the_project_dir() {
    let fixture = Fixture::new();
    fixture.write_output();
    let renderer = renderer(FakeRunner::with(vec![success()]), Some("/Apps/Chrome"));

    renderer.render(&fixture.request).await.unwrap();

    let calls = renderer.runner.calls();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    let stage = staging_dir(&fixture.request.output);
    assert_eq!(
        call.program,
        PathBuf::from(PROJECT).join("node_modules/.bin/remotion")
    );
    assert_eq!(call.cwd, Some(PathBuf::from(PROJECT)));
    assert_eq!(
        call.args,
        vec![
            "render".to_owned(),
            "src/index.ts".into(),
            "Short".into(),
            path(&fixture.request.output),
            "--props".into(),
            path(&stage.join("props.json")),
            "--public-dir".into(),
            path(&stage),
            "--log".into(),
            "error".into(),
            "--browser-executable".into(),
            "/Apps/Chrome".into(),
        ]
    );
}

#[tokio::test]
async fn without_a_browser_remotion_picks_its_own() {
    let fixture = Fixture::new();
    fixture.write_output();
    let renderer = renderer(FakeRunner::with(vec![success()]), None);

    renderer.render(&fixture.request).await.unwrap();

    let args = &renderer.runner.calls()[0].args;
    assert!(!args.contains(&"--browser-executable".to_owned()));
}

#[tokio::test]
async fn staging_folder_is_removed_after_success() {
    let fixture = Fixture::new();
    fixture.write_output();
    let renderer = renderer(FakeRunner::with(vec![success()]), None);

    renderer.render(&fixture.request).await.unwrap();

    assert!(!staging_dir(&fixture.request.output).exists());
}

#[tokio::test]
async fn failure_keeps_staged_files_and_reports_stderr() {
    let fixture = Fixture::new();
    let renderer = renderer(
        FakeRunner::with(vec![Ok(RunOutput {
            success: false,
            stdout: String::new(),
            stderr: "Bundling...\n\nError: Target closed\n".into(),
        })]),
        None,
    );

    let result = renderer.render(&fixture.request).await;

    let Err(RenderError::Failed(reason)) = result else {
        panic!("expected Failed, got {result:?}");
    };
    assert!(reason.contains("Error: Target closed"), "{reason}");
    let stage = staging_dir(&fixture.request.output);
    assert_eq!(std::fs::read(stage.join("audio.mp3")).unwrap(), b"mp3");
    assert_eq!(std::fs::read(stage.join("scene-1.png")).unwrap(), b"png");
    let props: serde_json::Value =
        serde_json::from_slice(&std::fs::read(stage.join("props.json")).unwrap()).unwrap();
    assert_eq!(props["scenes"][1]["image"], "scene-1.png");
}

#[tokio::test]
async fn success_without_an_output_file_is_a_failure() {
    let fixture = Fixture::new();
    let renderer = renderer(FakeRunner::with(vec![success()]), None);

    let result = renderer.render(&fixture.request).await;

    assert!(matches!(result, Err(RenderError::Failed(r)) if r.contains("was not written")));
}

#[tokio::test]
async fn missing_remotion_install_is_unavailable() {
    let fixture = Fixture::new();
    let renderer = renderer(
        FakeRunner::with(vec![Err(RunError::NotFound("remotion".into()))]),
        None,
    );

    let result = renderer.render(&fixture.request).await;

    assert!(matches!(result, Err(RenderError::Unavailable(r)) if r.contains("pnpm install")));
}

#[tokio::test]
async fn slow_render_times_out() {
    let fixture = Fixture::new();
    let renderer = renderer(
        FakeRunner::with(vec![Err(RunError::Timeout(Duration::from_secs(60)))]),
        None,
    );

    assert_eq!(
        renderer.render(&fixture.request).await,
        Err(RenderError::Timeout(Duration::from_secs(60)))
    );
}

#[tokio::test]
async fn missing_inputs_are_rejected_before_running_anything() {
    let mut no_audio = Fixture::new();
    no_audio.request.audio = no_audio.dir.path().join("nope.mp3");
    let mut no_image = Fixture::new();
    no_image.request.scenes[1].image = Some(no_image.dir.path().join("nope.png"));
    let mut no_scenes = Fixture::new();
    no_scenes.request.scenes.clear();
    let mut zero = Fixture::new();
    zero.request.duration = Duration::ZERO;

    for fixture in [no_audio, no_image, no_scenes, zero] {
        let renderer = renderer(FakeRunner::default(), None);
        let result = renderer.render(&fixture.request).await;
        assert!(
            matches!(result, Err(RenderError::InvalidInput(_))),
            "{result:?}"
        );
        assert_eq!(renderer.runner.calls().len(), 0);
    }
}

#[test]
fn props_match_the_composition_contract() {
    let fixture = Fixture::new();

    let value = props(&fixture.request, &[None, Some("scene-1.png".into())]);

    assert_eq!(
        value,
        json!({
            "audio": "audio.mp3",
            "durationSeconds": 4.5,
            "scenes": [
                { "kind": "TitleCard", "start": 0.0, "end": 2.0, "image": null },
                { "kind": "Photo", "start": 2.0, "end": 4.5, "image": "scene-1.png" }
            ],
            "words": [ { "text": "Aflitos", "start": 2.1, "end": 2.6 } ]
        })
    );
}

#[test]
fn staging_dir_sits_next_to_the_output() {
    assert_eq!(
        staging_dir(Path::new("/videos/aflitos.mp4")),
        PathBuf::from("/videos/aflitos.mp4.assets")
    );
}

/// Full pipeline minus Claude: real Edge narration, real Commons image,
/// real Remotion render. Needs network and a working Chrome. Run with:
/// `cargo test -p shortwright-adapters real_remotion -- --ignored --nocapture`
#[tokio::test]
#[ignore = "slow: narrates, downloads an image and renders a real video"]
async fn real_remotion_renders_a_short() {
    use shortwright_application::ports::{ImageSearch, NarrationRequest, Narrator};
    use shortwright_domain::VoiceId;

    use crate::edge_tts::{EdgeTtsConfig, EdgeTtsNarrator};
    use crate::http::ReqwestHttpClient;
    use crate::wikimedia::CommonsImageSearch;

    let work = std::env::temp_dir().join("shortwright-real-render");
    std::fs::create_dir_all(&work).unwrap();

    let narration = EdgeTtsNarrator::new(EdgeTtsConfig::default())
        .narrate(&NarrationRequest {
            voice: VoiceId::new("pt-BR-AntonioNeural").unwrap(),
            segments: vec![
                "Maio de 2005. O Grêmio precisava de um milagre.".into(),
                "Com sete jogadores em campo, aconteceu a Batalha dos Aflitos.".into(),
            ],
        })
        .await
        .unwrap();
    let audio = work.join("narration.mp3");
    std::fs::write(&audio, &narration.audio_mp3).unwrap();

    let images = CommonsImageSearch::new(ReqwestHttpClient::new(Duration::from_secs(30)).unwrap());
    let found = images.search("Estádio dos Aflitos", 1).await.unwrap();
    let image = work.join("scene.jpg");
    std::fs::write(&image, images.download(&found[0]).await.unwrap()).unwrap();

    let request = RenderRequest {
        audio,
        duration: narration.duration,
        scenes: narration
            .segments
            .iter()
            .map(|segment| RenderScene {
                kind: "Photo".into(),
                start: segment.start,
                end: segment.end,
                image: Some(image.clone()),
            })
            .collect(),
        words: narration
            .segments
            .iter()
            .flat_map(|s| s.words.clone())
            .collect(),
        output: work.join("short.mp4"),
    };
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/renderer");
    RemotionRenderer::new(RemotionConfig::new(project))
        .render(&request)
        .await
        .unwrap();

    println!("video: {}", request.output.display());
    assert!(std::fs::metadata(&request.output).unwrap().len() > 100_000);
}
