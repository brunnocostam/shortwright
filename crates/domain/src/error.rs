use std::time::Duration;

/// Every rule violation the domain can report. Typed so callers (UI, Telegram,
/// jobs) can show actionable messages instead of strings.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DomainError {
    #[error("cannot {action} while the {aggregate} is {state}")]
    InvalidTransition {
        aggregate: &'static str,
        state: &'static str,
        action: &'static str,
    },

    #[error("a script needs at least one source before it can be approved")]
    ScriptWithoutSources,

    #[error("script is too long: estimated {estimated:?}, limit {limit:?}")]
    ScriptTooLong {
        estimated: Duration,
        limit: Duration,
    },

    #[error("a script needs a hook and at least one scene")]
    EmptyScript,

    #[error("invalid source url: {0}")]
    InvalidSourceUrl(String),

    #[error("{field} must not be blank")]
    Blank { field: &'static str },

    #[error("invalid locale {0:?}: expected a tag like \"pt-BR\" or \"en\"")]
    InvalidLocale(String),

    #[error("invalid niche pack id {0:?}: use lowercase letters, digits and hyphens")]
    InvalidNichePackId(String),

    #[error("duration {value:?} is out of range ({min:?} to {max:?})")]
    DurationOutOfRange {
        value: Duration,
        min: Duration,
        max: Duration,
    },
}
