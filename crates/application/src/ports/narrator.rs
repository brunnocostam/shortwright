//! Port for turning script text into narrated audio with word timings.

use std::time::Duration;

use async_trait::async_trait;
use shortwright_domain::VoiceId;

/// What to narrate: ordered text segments (hook, then scenes) and the voice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NarrationRequest {
    pub voice: VoiceId,
    pub segments: Vec<String>,
}

/// A spoken word and when it is heard, relative to the start of the audio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordTiming {
    pub text: String,
    pub start: Duration,
    pub end: Duration,
}

/// Where one request segment sits in the final audio. The renderer uses
/// `start`/`end` to sync scenes and `words` to draw captions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NarratedSegment {
    pub start: Duration,
    pub end: Duration,
    pub words: Vec<WordTiming>,
}

/// The finished narration: one MP3 plus one [`NarratedSegment`] per request segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Narration {
    pub audio_mp3: Vec<u8>,
    pub duration: Duration,
    pub segments: Vec<NarratedSegment>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NarratorError {
    #[error("nothing to narrate: segment {index} is blank")]
    BlankSegment { index: usize },
    #[error("narration service unavailable: {0}")]
    Unavailable(String),
    #[error("narration timed out after {0:?}")]
    Timeout(Duration),
    #[error("narration failed: {0}")]
    Failed(String),
}

#[async_trait]
pub trait Narrator: Send + Sync {
    /// Narrates every segment in order and returns a single audio track.
    ///
    /// # Errors
    /// [`NarratorError`] when a segment is blank or the TTS service fails.
    async fn narrate(&self, request: &NarrationRequest) -> Result<Narration, NarratorError>;
}
