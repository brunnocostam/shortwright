//! Shortwright domain model.
//!
//! Pure Rust: no I/O, no async runtime, no framework types. Everything here is
//! deterministic and unit-testable. Identifiers and clocks are provided by the
//! application layer.

pub mod channel;
pub mod error;
pub mod idea;
pub mod ids;
pub mod script;
pub mod short;

pub use channel::{
    Channel, ChannelName, ChannelSettings, Locale, NichePackId, TelegramChatId, VoiceId,
};
pub use error::DomainError;
pub use idea::{Fingerprint, Idea, IdeaStatus, find_duplicate};
pub use ids::{ChannelId, IdeaId, ShortId};
pub use script::{Scene, SceneKind, Script, Source, SourceUrl};
pub use short::{PublishedVideoId, RenderRef, Short, ShortState};
