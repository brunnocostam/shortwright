//! Port: something that writes idea suggestions and scripts (an LLM).

use std::time::Duration;

use async_trait::async_trait;
use shortwright_domain::{Locale, Script};

/// What the writer needs to know about the channel it writes for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriterBrief {
    pub channel_name: String,
    pub locale: Locale,
    /// Persona, tone and story structure, taken from the niche pack prompts.
    pub niche_instructions: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdeaRequest {
    pub brief: WriterBrief,
    pub count: usize,
    /// Titles already suggested, used or discarded: never suggest them again.
    pub avoid: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdeaSuggestion {
    pub title: String,
    /// One or two sentences: the hook and why it works as a short.
    pub angle: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptRequest {
    pub brief: WriterBrief,
    pub idea_title: String,
    pub max_duration: Duration,
    /// Scene templates the writer may use (core catalog + niche pack).
    pub scene_kinds: Vec<String>,
}

/// Cost and time spent by the writer, shown in the job history.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Usage {
    /// Equivalent API cost reported by the provider. On a subscription this
    /// is not billed but counts against the plan's usage limits.
    pub cost_usd: f64,
    pub duration: Duration,
    pub attempts: u32,
}

/// A value plus the usage it took to produce it.
#[derive(Debug, Clone, PartialEq)]
pub struct Written<T> {
    pub value: T,
    pub usage: Usage,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScriptWriterError {
    /// Not installed, not logged in, misconfigured: the user must act.
    #[error("script writer unavailable: {0}")]
    Unavailable(String),

    /// The writer answered, but never in a valid shape.
    #[error("script writer returned invalid output after {attempts} attempt(s): {reason}")]
    InvalidOutput { attempts: u32, reason: String },

    #[error("script writer timed out after {0:?}")]
    Timeout(Duration),

    /// Anything else (provider error, crash). Usually worth a retry.
    #[error("script writer failed: {0}")]
    Failed(String),
}

#[async_trait]
pub trait ScriptWriter: Send + Sync {
    /// # Errors
    /// See [`ScriptWriterError`].
    async fn suggest_ideas(
        &self,
        request: &IdeaRequest,
    ) -> Result<Written<Vec<IdeaSuggestion>>, ScriptWriterError>;

    /// Returns a script that already passed domain validation and uses only
    /// the requested scene kinds.
    ///
    /// # Errors
    /// See [`ScriptWriterError`].
    async fn write_script(
        &self,
        request: &ScriptRequest,
    ) -> Result<Written<Script>, ScriptWriterError>;
}
