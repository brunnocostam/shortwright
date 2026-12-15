//! [`Narrator`] adapter backed by Microsoft Edge's online "Read aloud" voices.
//!
//! Each script segment is synthesized separately, so we know exactly where
//! every scene starts and ends; the MP3 clips are then concatenated (MP3 is a
//! sequence of self-contained frames, so byte concatenation is a valid file).
//!
//! The network call sits behind the [`SpeechEngine`] seam: unit tests use a
//! fake engine and the real one ([`MsEdgeEngine`]) is exercised by an ignored test.

use std::time::Duration;

use async_trait::async_trait;
use shortwright_application::ports::{
    NarratedSegment, Narration, NarrationRequest, Narrator, NarratorError, WordTiming,
};

#[cfg(test)]
mod tests;

/// Constant-bitrate output, so a clip's duration follows from its byte length.
const AUDIO_FORMAT: &str = "audio-24khz-48kbitrate-mono-mp3";
const AUDIO_BYTES_PER_SECOND: u64 = 48_000 / 8;
/// Edge reports offsets and durations in 100-nanosecond ticks.
const NANOS_PER_TICK: u64 = 100;

/// A word boundary as the TTS service reports it, relative to its own clip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawWord {
    pub text: String,
    pub offset_ticks: u64,
    pub duration_ticks: u64,
}

/// One synthesized segment: MP3 bytes plus its word boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpeechClip {
    pub audio_mp3: Vec<u8>,
    pub words: Vec<RawWord>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    #[error("could not connect: {0}")]
    Connect(String),
    #[error("synthesis failed: {0}")]
    Protocol(String),
}

/// Seam over the TTS service. `ssml_text` is already XML-escaped.
#[async_trait]
pub trait SpeechEngine: Send + Sync {
    async fn synthesize(&self, ssml_text: &str, voice: &str) -> Result<SpeechClip, EngineError>;
}

/// The real engine: one websocket connection per segment.
#[derive(Debug, Default, Clone, Copy)]
pub struct MsEdgeEngine;

#[async_trait]
impl SpeechEngine for MsEdgeEngine {
    async fn synthesize(&self, ssml_text: &str, voice: &str) -> Result<SpeechClip, EngineError> {
        let mut client = msedge_tts::tts::client::tokio_runtime::connect_async()
            .await
            .map_err(|e| EngineError::Connect(e.to_string()))?;
        let config = msedge_tts::tts::SpeechConfig {
            voice_name: voice.to_owned(),
            audio_format: AUDIO_FORMAT.to_owned(),
            pitch: 0,
            rate: 0,
            volume: 0,
        };
        let audio = client
            .synthesize(ssml_text, &config)
            .await
            .map_err(|e| EngineError::Protocol(e.to_string()))?;
        let words = audio
            .audio_metadata
            .into_iter()
            .filter(|m| m.metadata_type.as_deref() == Some("WordBoundary"))
            .filter_map(|m| {
                m.text.map(|text| RawWord {
                    text,
                    offset_ticks: m.offset,
                    duration_ticks: m.duration,
                })
            })
            .collect();
        Ok(SpeechClip {
            audio_mp3: audio.audio_bytes,
            words,
        })
    }
}

#[derive(Debug, Clone)]
pub struct EdgeTtsConfig {
    pub timeout_per_segment: Duration,
    pub max_attempts: u32,
}

impl Default for EdgeTtsConfig {
    fn default() -> Self {
        Self {
            timeout_per_segment: Duration::from_secs(60),
            max_attempts: 2,
        }
    }
}

pub struct EdgeTtsNarrator<E = MsEdgeEngine> {
    config: EdgeTtsConfig,
    engine: E,
}

impl EdgeTtsNarrator<MsEdgeEngine> {
    pub fn new(config: EdgeTtsConfig) -> Self {
        Self::with_engine(config, MsEdgeEngine)
    }
}

impl<E: SpeechEngine> EdgeTtsNarrator<E> {
    pub fn with_engine(config: EdgeTtsConfig, engine: E) -> Self {
        Self { config, engine }
    }

    /// Synthesizes one segment, retrying transient failures.
    async fn synthesize_segment(
        &self,
        text: &str,
        voice: &str,
    ) -> Result<SpeechClip, NarratorError> {
        let escaped = escape_xml(text);
        let mut last_error = NarratorError::Failed("no attempt was made".to_owned());
        for _ in 0..self.config.max_attempts.max(1) {
            let outcome = tokio::time::timeout(
                self.config.timeout_per_segment,
                self.engine.synthesize(&escaped, voice),
            )
            .await;
            last_error = match outcome {
                Ok(Ok(clip)) if !clip.audio_mp3.is_empty() => return Ok(clip),
                Ok(Ok(_)) => NarratorError::Failed(format!(
                    "the service returned no audio; is `{voice}` a valid Edge voice?"
                )),
                Ok(Err(EngineError::Connect(reason))) => NarratorError::Unavailable(reason),
                Ok(Err(EngineError::Protocol(reason))) => NarratorError::Failed(reason),
                Err(_) => NarratorError::Timeout(self.config.timeout_per_segment),
            };
        }
        Err(last_error)
    }
}

#[async_trait]
impl<E: SpeechEngine> Narrator for EdgeTtsNarrator<E> {
    async fn narrate(&self, request: &NarrationRequest) -> Result<Narration, NarratorError> {
        if let Some(index) = request.segments.iter().position(|s| s.trim().is_empty()) {
            return Err(NarratorError::BlankSegment { index });
        }
        let mut clips = Vec::with_capacity(request.segments.len());
        for segment in &request.segments {
            clips.push(
                self.synthesize_segment(segment, request.voice.as_str())
                    .await?,
            );
        }
        Ok(assemble(clips))
    }
}

/// Concatenates clips and shifts each clip's word timings by the audio before it.
fn assemble(clips: Vec<SpeechClip>) -> Narration {
    let mut audio_mp3 = Vec::new();
    let mut segments = Vec::with_capacity(clips.len());
    let mut cursor = Duration::ZERO;
    for clip in clips {
        let start = cursor;
        let words = clip
            .words
            .into_iter()
            .map(|w| {
                let word_start = start + ticks(w.offset_ticks);
                WordTiming {
                    text: unescape_xml(&w.text),
                    start: word_start,
                    end: word_start + ticks(w.duration_ticks),
                }
            })
            // Unescape first: "&amp;" has letters, "&" does not.
            .filter(|w| w.text.chars().any(char::is_alphanumeric))
            .collect();
        cursor += mp3_duration(clip.audio_mp3.len());
        audio_mp3.extend(clip.audio_mp3);
        segments.push(NarratedSegment {
            start,
            end: cursor,
            words,
        });
    }
    Narration {
        audio_mp3,
        duration: cursor,
        segments,
    }
}

fn ticks(ticks: u64) -> Duration {
    Duration::from_nanos(ticks * NANOS_PER_TICK)
}

fn mp3_duration(bytes: usize) -> Duration {
    let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
    Duration::from_micros(bytes * 1_000_000 / AUDIO_BYTES_PER_SECOND)
}

/// The service embeds our text in SSML (XML) without escaping it, so a
/// script containing `&` or `<` would break the request.
fn escape_xml(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(c),
        }
    }
    escaped
}

fn unescape_xml(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}
