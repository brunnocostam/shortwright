//! The `Channel` aggregate: a publishing destination and the settings shared
//! by every short produced for it.

use std::time::Duration;

use crate::{ChannelId, DomainError, Short, ShortId};

/// Shortest target duration a channel may configure.
pub const MIN_SHORT_DURATION: Duration = Duration::from_secs(15);
/// Longest duration `YouTube` accepts for a Short (3 minutes).
pub const MAX_SHORT_DURATION: Duration = Duration::from_secs(180);

/// Display name of a channel. Trimmed, never blank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelName(String);

impl ChannelName {
    /// # Errors
    /// [`DomainError::Blank`] when the name is empty or whitespace.
    pub fn new(name: impl Into<String>) -> Result<Self, DomainError> {
        let name = name.into();
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(DomainError::Blank {
                field: "channel name",
            });
        }
        Ok(Self(trimmed.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Language tag of the channel's content, e.g. `pt-BR`, `en`, `es-ES`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Locale(String);

impl Locale {
    /// Accepts `ll` or `ll-RR` (2–3 lowercase letters, optional 2-letter
    /// uppercase region).
    ///
    /// # Errors
    /// [`DomainError::InvalidLocale`] for any other shape.
    pub fn parse(tag: impl Into<String>) -> Result<Self, DomainError> {
        let tag = tag.into();
        let mut parts = tag.split('-');
        let language = parts.next().unwrap_or_default();
        let region = parts.next();
        let valid_language =
            (2..=3).contains(&language.len()) && language.bytes().all(|b| b.is_ascii_lowercase());
        let valid_region =
            region.is_none_or(|r| r.len() == 2 && r.bytes().all(|b| b.is_ascii_uppercase()));
        if valid_language && valid_region && parts.next().is_none() {
            Ok(Self(tag))
        } else {
            Err(DomainError::InvalidLocale(tag))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Narration voice understood by the configured narrator (e.g. `pt-BR-AntonioNeural`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceId(String);

impl VoiceId {
    /// # Errors
    /// [`DomainError::Blank`] when the voice is empty or whitespace.
    pub fn new(voice: impl Into<String>) -> Result<Self, DomainError> {
        let voice = voice.into();
        if voice.trim().is_empty() {
            return Err(DomainError::Blank { field: "voice" });
        }
        Ok(Self(voice))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Folder-style identifier of a niche pack, e.g. `history-curiosities`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NichePackId(String);

impl NichePackId {
    /// # Errors
    /// [`DomainError::InvalidNichePackId`] unless the id is lowercase kebab-case.
    pub fn parse(id: impl Into<String>) -> Result<Self, DomainError> {
        let id = id.into();
        let valid = !id.is_empty()
            && id.split('-').all(|segment| {
                !segment.is_empty()
                    && segment
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            });
        if valid {
            Ok(Self(id))
        } else {
            Err(DomainError::InvalidNichePackId(id))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Telegram chat allowed to receive notifications and send approvals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TelegramChatId(pub i64);

/// Everything needed to create a channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelSettings {
    pub name: ChannelName,
    pub niche: NichePackId,
    pub locale: Locale,
    pub voice: VoiceId,
    pub max_short_duration: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    id: ChannelId,
    name: ChannelName,
    niche: NichePackId,
    locale: Locale,
    voice: VoiceId,
    max_short_duration: Duration,
    telegram: Option<TelegramChatId>,
}

impl Channel {
    /// # Errors
    /// [`DomainError::DurationOutOfRange`] when the max duration is outside
    /// [`MIN_SHORT_DURATION`]..=[`MAX_SHORT_DURATION`].
    pub fn new(id: ChannelId, settings: ChannelSettings) -> Result<Self, DomainError> {
        validate_max_duration(settings.max_short_duration)?;
        Ok(Self {
            id,
            name: settings.name,
            niche: settings.niche,
            locale: settings.locale,
            voice: settings.voice,
            max_short_duration: settings.max_short_duration,
            telegram: None,
        })
    }

    pub const fn id(&self) -> ChannelId {
        self.id
    }

    pub const fn name(&self) -> &ChannelName {
        &self.name
    }

    pub const fn niche(&self) -> &NichePackId {
        &self.niche
    }

    pub const fn locale(&self) -> &Locale {
        &self.locale
    }

    pub const fn voice(&self) -> &VoiceId {
        &self.voice
    }

    pub const fn max_short_duration(&self) -> Duration {
        self.max_short_duration
    }

    pub const fn telegram(&self) -> Option<TelegramChatId> {
        self.telegram
    }

    pub fn rename(&mut self, name: ChannelName) {
        self.name = name;
    }

    pub fn change_voice(&mut self, voice: VoiceId) {
        self.voice = voice;
    }

    /// # Errors
    /// [`DomainError::DurationOutOfRange`]; the channel is left unchanged.
    pub fn change_max_short_duration(&mut self, max: Duration) -> Result<(), DomainError> {
        validate_max_duration(max)?;
        self.max_short_duration = max;
        Ok(())
    }

    pub fn link_telegram(&mut self, chat: TelegramChatId) {
        self.telegram = Some(chat);
    }

    pub fn unlink_telegram(&mut self) {
        self.telegram = None;
    }

    /// Factory: a new draft short for this channel, using the channel's
    /// duration limit.
    pub fn new_short(&self, id: ShortId) -> Short {
        Short::new(id, self.id, self.max_short_duration)
    }
}

fn validate_max_duration(value: Duration) -> Result<(), DomainError> {
    if (MIN_SHORT_DURATION..=MAX_SHORT_DURATION).contains(&value) {
        Ok(())
    } else {
        Err(DomainError::DurationOutOfRange {
            value,
            min: MIN_SHORT_DURATION,
            max: MAX_SHORT_DURATION,
        })
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::ShortState;

    fn settings(max_secs: u64) -> ChannelSettings {
        ChannelSettings {
            name: ChannelName::new("Histórias do Futebol").unwrap(),
            niche: NichePackId::parse("football").unwrap(),
            locale: Locale::parse("pt-BR").unwrap(),
            voice: VoiceId::new("pt-BR-AntonioNeural").unwrap(),
            max_short_duration: Duration::from_secs(max_secs),
        }
    }

    fn channel() -> Channel {
        Channel::new(ChannelId::from_uuid(Uuid::from_u128(7)), settings(60)).unwrap()
    }

    #[test]
    fn channel_name_is_trimmed_and_not_blank() {
        assert_eq!(
            ChannelName::new("  Meu canal ").unwrap().as_str(),
            "Meu canal"
        );
        assert_eq!(
            ChannelName::new("   "),
            Err(DomainError::Blank {
                field: "channel name"
            })
        );
    }

    #[test]
    fn locale_accepts_language_and_optional_region() {
        for ok in ["pt-BR", "en", "es-ES", "fil"] {
            assert!(Locale::parse(ok).is_ok(), "{ok:?} should be accepted");
        }
    }

    #[test]
    fn locale_rejects_malformed_tags() {
        for bad in ["", "PT-br", "pt_BR", "portuguese", "pt-", "pt-BRA", "p"] {
            assert!(
                matches!(Locale::parse(bad), Err(DomainError::InvalidLocale(_))),
                "{bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn voice_is_not_blank() {
        assert_eq!(VoiceId::new(""), Err(DomainError::Blank { field: "voice" }));
    }

    #[test]
    fn niche_pack_id_must_be_kebab_case() {
        for ok in ["football", "history-curiosities", "top10-facts"] {
            assert!(NichePackId::parse(ok).is_ok(), "{ok:?} should be accepted");
        }
        for bad in [
            "",
            "Football",
            "history_curiosities",
            "-x",
            "x-",
            "a--b",
            "../etc",
        ] {
            assert!(
                matches!(
                    NichePackId::parse(bad),
                    Err(DomainError::InvalidNichePackId(_))
                ),
                "{bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn new_channel_keeps_settings_and_has_no_telegram() {
        let c = channel();
        assert_eq!(c.name().as_str(), "Histórias do Futebol");
        assert_eq!(c.niche().as_str(), "football");
        assert_eq!(c.locale().as_str(), "pt-BR");
        assert_eq!(c.voice().as_str(), "pt-BR-AntonioNeural");
        assert_eq!(c.max_short_duration(), Duration::from_secs(60));
        assert_eq!(c.telegram(), None);
    }

    #[test]
    fn max_duration_must_fit_youtube_shorts_limits() {
        for secs in [14, 181] {
            assert!(matches!(
                Channel::new(ChannelId::from_uuid(Uuid::from_u128(1)), settings(secs)),
                Err(DomainError::DurationOutOfRange { .. })
            ));
        }
        for secs in [15, 180] {
            assert!(Channel::new(ChannelId::from_uuid(Uuid::from_u128(1)), settings(secs)).is_ok());
        }
    }

    #[test]
    fn changing_max_duration_validates_and_keeps_old_value_on_error() {
        let mut c = channel();
        c.change_max_short_duration(Duration::from_secs(90))
            .unwrap();
        assert_eq!(c.max_short_duration(), Duration::from_secs(90));
        assert!(
            c.change_max_short_duration(Duration::from_secs(600))
                .is_err()
        );
        assert_eq!(c.max_short_duration(), Duration::from_secs(90));
    }

    #[test]
    fn rename_and_change_voice() {
        let mut c = channel();
        c.rename(ChannelName::new("Novo nome").unwrap());
        c.change_voice(VoiceId::new("pt-BR-FranciscaNeural").unwrap());
        assert_eq!(c.name().as_str(), "Novo nome");
        assert_eq!(c.voice().as_str(), "pt-BR-FranciscaNeural");
    }

    #[test]
    fn telegram_can_be_linked_and_unlinked() {
        let mut c = channel();
        c.link_telegram(TelegramChatId(123_456));
        assert_eq!(c.telegram(), Some(TelegramChatId(123_456)));
        c.unlink_telegram();
        assert_eq!(c.telegram(), None);
    }

    #[test]
    fn new_short_belongs_to_channel_and_starts_as_draft() {
        let c = channel();
        let s = c.new_short(ShortId::from_uuid(Uuid::from_u128(99)));
        assert_eq!(s.channel(), c.id());
        assert_eq!(s.state(), &ShortState::Draft);
        assert_eq!(s.max_duration(), Duration::from_secs(60));
    }
}
