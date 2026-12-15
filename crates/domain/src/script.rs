use std::time::Duration;

use crate::DomainError;

/// Average narration pace used to estimate duration (≈150 words per minute).
const WORDS_PER_SECOND: f64 = 2.5;

/// Scene template identifier, e.g. `TitleCard`, `Photo`. Must exist in the
/// channel's scene catalog (validated by the application layer).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SceneKind(String);

impl SceneKind {
    /// # Errors
    /// Returns [`DomainError::Blank`] when `kind` is empty or whitespace.
    pub fn new(kind: impl Into<String>) -> Result<Self, DomainError> {
        let kind = kind.into();
        if kind.trim().is_empty() {
            return Err(DomainError::Blank {
                field: "scene kind",
            });
        }
        Ok(Self(kind))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scene {
    pub kind: SceneKind,
    pub narration: String,
    /// Keywords to find the scene's image, e.g. `Grêmio Náutico Aflitos 2005`.
    pub visual_query: String,
}

/// An `http(s)` URL a fact in the script can be checked against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceUrl(String);

impl SourceUrl {
    /// # Errors
    /// Returns [`DomainError::InvalidSourceUrl`] unless the url is `http(s)://` with a host.
    pub fn parse(url: impl Into<String>) -> Result<Self, DomainError> {
        let url = url.into();
        let host = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .map(|rest| rest.split(['/', '?', '#']).next().unwrap_or_default());
        match host {
            Some(host) if !host.is_empty() => Ok(Self(url)),
            _ => Err(DomainError::InvalidSourceUrl(url)),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub url: SourceUrl,
    pub title: String,
}

/// The narrated script of a short: a hook followed by scenes, backed by sources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    hook: String,
    scenes: Vec<Scene>,
    sources: Vec<Source>,
}

impl Script {
    /// # Errors
    /// Returns [`DomainError::EmptyScript`] when the hook is blank or there are no scenes.
    pub fn new(
        hook: impl Into<String>,
        scenes: Vec<Scene>,
        sources: Vec<Source>,
    ) -> Result<Self, DomainError> {
        let hook = hook.into();
        if hook.trim().is_empty() || scenes.is_empty() {
            return Err(DomainError::EmptyScript);
        }
        Ok(Self {
            hook,
            scenes,
            sources,
        })
    }

    pub fn hook(&self) -> &str {
        &self.hook
    }

    pub fn scenes(&self) -> &[Scene] {
        &self.scenes
    }

    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    /// The texts to narrate, in order: the hook, then each scene's narration.
    /// Segment `0` is the hook and segment `i + 1` is scene `i`.
    pub fn narration_segments(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.hook.as_str()).chain(self.scenes.iter().map(|s| s.narration.as_str()))
    }

    /// Narration length estimated from the word count of hook + scenes.
    pub fn estimated_duration(&self) -> Duration {
        let words = self
            .narration_segments()
            .map(|text| text.split_whitespace().count())
            .sum::<usize>();
        #[allow(clippy::cast_precision_loss)] // word counts are far below 2^52
        Duration::from_secs_f64(words as f64 / WORDS_PER_SECOND)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(narration: &str) -> Scene {
        Scene {
            kind: SceneKind::new("TitleCard").unwrap(),
            narration: narration.to_owned(),
            visual_query: String::new(),
        }
    }

    #[test]
    fn scene_kind_rejects_blank() {
        assert_eq!(
            SceneKind::new("  "),
            Err(DomainError::Blank {
                field: "scene kind"
            })
        );
    }

    #[test]
    fn source_url_accepts_http_and_https() {
        assert!(SourceUrl::parse("https://pt.wikipedia.org/wiki/Batalha_dos_Aflitos").is_ok());
        assert!(SourceUrl::parse("http://example.com/x").is_ok());
    }

    #[test]
    fn source_url_rejects_other_schemes_and_missing_host() {
        for bad in [
            "ftp://example.com",
            "javascript:alert(1)",
            "https://",
            "example.com",
            "",
        ] {
            assert!(
                matches!(SourceUrl::parse(bad), Err(DomainError::InvalidSourceUrl(_))),
                "{bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn script_requires_hook_and_scenes() {
        assert_eq!(
            Script::new("   ", vec![scene("a")], vec![]),
            Err(DomainError::EmptyScript)
        );
        assert_eq!(
            Script::new("Hook", vec![], vec![]),
            Err(DomainError::EmptyScript)
        );
    }

    #[test]
    fn estimated_duration_counts_hook_and_scene_words() {
        // 5 words in hook + 20 words in scenes = 25 words / 2.5 wps = 10 s
        let script = Script::new(
            "one two three four five",
            vec![scene(&"word ".repeat(10)), scene(&"word ".repeat(10))],
            vec![],
        )
        .unwrap();
        assert_eq!(script.estimated_duration(), Duration::from_secs(10));
    }

    #[test]
    fn narration_segments_are_hook_then_scenes_in_order() {
        let script = Script::new("Hook", vec![scene("First"), scene("Second")], vec![]).unwrap();
        assert_eq!(
            script.narration_segments().collect::<Vec<_>>(),
            vec!["Hook", "First", "Second"]
        );
    }
}
