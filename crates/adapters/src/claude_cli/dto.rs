//! Wire formats: the CLI's JSON envelope and the payloads our schemas ask for.

use serde::Deserialize;
use serde_json::Value;

/// Subset of `claude -p --output-format json` we rely on.
#[derive(Debug, Deserialize)]
pub struct Envelope {
    #[serde(default)]
    pub is_error: bool,
    pub result: Option<String>,
    pub structured_output: Option<Value>,
    pub total_cost_usd: Option<f64>,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct IdeasPayload {
    pub ideas: Vec<IdeaDto>,
}

#[derive(Debug, Deserialize)]
pub struct IdeaDto {
    pub title: String,
    pub angle: String,
}

#[derive(Debug, Deserialize)]
pub struct ScriptPayload {
    pub hook: String,
    pub scenes: Vec<SceneDto>,
    pub sources: Vec<SourceDto>,
}

#[derive(Debug, Deserialize)]
pub struct SceneDto {
    pub kind: String,
    pub narration: String,
    pub visual_query: String,
}

#[derive(Debug, Deserialize)]
pub struct SourceDto {
    pub url: String,
    pub title: String,
}
