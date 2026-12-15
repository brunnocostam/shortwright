//! Port for turning narration, images and word timings into a video file.

use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;

use super::WordTiming;

/// One scene on the timeline. Times are absolute, from the start of the audio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderScene {
    pub kind: String,
    pub start: Duration,
    pub end: Duration,
    /// Local image file, or `None` for a text-only scene.
    pub image: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderRequest {
    /// Local MP3 with the full narration.
    pub audio: PathBuf,
    pub duration: Duration,
    pub scenes: Vec<RenderScene>,
    /// Every spoken word, for captions.
    pub words: Vec<WordTiming>,
    /// Where to write the `.mp4`.
    pub output: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RenderError {
    #[error("invalid render request: {0}")]
    InvalidInput(String),
    #[error("renderer unavailable: {0}")]
    Unavailable(String),
    #[error("render timed out after {0:?}")]
    Timeout(Duration),
    #[error("render failed: {0}")]
    Failed(String),
}

#[async_trait]
pub trait VideoRenderer: Send + Sync {
    /// Renders the request to `request.output`.
    ///
    /// # Errors
    /// [`RenderError`] when inputs are missing or the render fails.
    async fn render(&self, request: &RenderRequest) -> Result<(), RenderError>;
}
