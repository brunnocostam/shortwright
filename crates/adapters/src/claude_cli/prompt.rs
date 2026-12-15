//! Prompts and JSON Schemas sent to the Claude CLI.
//!
//! The schema is passed with `--json-schema`, so the CLI itself constrains the
//! output shape. Domain rules (valid URLs, duration, allowed scene kinds) are
//! still checked by us after parsing: the schema is a first line of defense,
//! not the source of truth.

use std::fmt::Write as _;

use serde_json::{Value, json};
use shortwright_application::ports::{IdeaRequest, ScriptRequest};

/// Narration pace assumed when telling the writer how many words fit.
const WORDS_PER_SECOND: f64 = 2.5;

pub fn ideas_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "ideas": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string" },
                        "angle": { "type": "string" }
                    },
                    "required": ["title", "angle"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["ideas"],
        "additionalProperties": false
    })
}

pub fn script_schema(scene_kinds: &[String]) -> Value {
    json!({
        "type": "object",
        "properties": {
            "hook": { "type": "string" },
            "scenes": {
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string", "enum": scene_kinds },
                        "narration": { "type": "string" },
                        "visual_query": { "type": "string" }
                    },
                    "required": ["kind", "narration", "visual_query"],
                    "additionalProperties": false
                }
            },
            "sources": {
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "properties": {
                        "url": { "type": "string" },
                        "title": { "type": "string" }
                    },
                    "required": ["url", "title"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["hook", "scenes", "sources"],
        "additionalProperties": false
    })
}

pub fn ideas_prompt(request: &IdeaRequest) -> String {
    let brief = &request.brief;
    let avoid = if request.avoid.is_empty() {
        "(none yet)".to_owned()
    } else {
        request
            .avoid
            .iter()
            .map(|t| format!("- {t}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!(
        "You are the head writer of the short-form video channel \"{channel}\".\n\
         Write in the language with tag {locale}.\n\n\
         Channel guidelines:\n{niche}\n\n\
         Suggest {count} ideas for new YouTube Shorts. Each idea is a well-known, \
         verifiable real story that can be told in under a minute.\n\
         Do NOT suggest any of these topics, or the same story under another title:\n{avoid}\n\n\
         For each idea give a short title and an angle (the hook and why it works).",
        channel = brief.channel_name,
        locale = brief.locale.as_str(),
        niche = brief.niche_instructions,
        count = request.count,
    )
}

pub fn script_prompt(request: &ScriptRequest, previous_error: Option<&str>) -> String {
    let brief = &request.brief;
    let max_secs = request.max_duration.as_secs();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let max_words = (max_secs as f64 * WORDS_PER_SECOND) as u64;
    let mut prompt = format!(
        "You are the head writer of the short-form video channel \"{channel}\".\n\
         Write in the language with tag {locale}.\n\n\
         Channel guidelines:\n{niche}\n\n\
         Write the narration script of a YouTube Short about: \"{idea}\".\n\n\
         Rules:\n\
         - Research the facts with web search before writing. Every fact (dates, \
         scores, names, quotes) must be confirmed by the sources you list.\n\
         - List at least one source as a full https URL you actually consulted. \
         Prefer Wikipedia and official or reputable sports sources.\n\
         - The hook is the first sentence, spoken in the first 3 seconds.\n\
         - Hook plus all scene narrations must stay under {max_words} words \
         (about {max_secs} seconds of narration).\n\
         - Split the story into scenes. Use only these scene kinds: {kinds}.\n\
         - For each scene, give visual_query: 2 to 6 keywords to find a real \
         photo of what the scene shows on Wikimedia Commons (people, clubs, \
         stadiums, places, years). Use proper names, not abstract ideas.\n\
         - Never invent quotes. If unsure about a detail, leave it out.",
        channel = brief.channel_name,
        locale = brief.locale.as_str(),
        niche = brief.niche_instructions,
        idea = request.idea_title,
        kinds = request.scene_kinds.join(", "),
    );
    if let Some(error) = previous_error {
        let _ = write!(
            prompt,
            "\n\nYour previous answer was rejected for this reason: {error}\n\
             Fix it and answer again."
        );
    }
    prompt
}
