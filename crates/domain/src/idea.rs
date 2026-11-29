//! The `Idea` aggregate: a topic in a channel's backlog.
//!
//! Ideas are suggested (usually by the script writer), then approved or
//! discarded by the creator. An approved idea becomes a short. The
//! [`Fingerprint`] lets the app recognize the same topic written differently,
//! so it never suggests something already done or discarded.

use crate::{ChannelId, DomainError, IdeaId, ShortId};

/// Articles ignored when comparing titles (pt, es, en).
const IGNORED_WORDS: &[&str] = &[
    "a", "o", "as", "os", "um", "uma", "uns", "umas", "el", "la", "los", "las", "un", "una", "the",
    "an",
];

/// Normalized form of a title: lowercase, accents folded, punctuation and
/// articles removed, whitespace collapsed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Fingerprint(String);

impl Fingerprint {
    pub fn from_title(title: &str) -> Self {
        let folded: String = title
            .chars()
            .flat_map(char::to_lowercase)
            .map(fold_accent)
            .map(|c| if c.is_alphanumeric() { c } else { ' ' })
            .collect();
        let words: Vec<&str> = folded
            .split_whitespace()
            .filter(|word| !IGNORED_WORDS.contains(word))
            .collect();
        Self(words.join(" "))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdeaStatus {
    Suggested,
    Approved,
    Discarded,
    Used { short: ShortId },
}

impl IdeaStatus {
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Suggested => "suggested",
            Self::Approved => "approved",
            Self::Discarded => "discarded",
            Self::Used { .. } => "used",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Idea {
    id: IdeaId,
    channel: ChannelId,
    title: String,
    fingerprint: Fingerprint,
    status: IdeaStatus,
}

impl Idea {
    /// A new idea in [`IdeaStatus::Suggested`]. The title is trimmed.
    ///
    /// # Errors
    /// [`DomainError::Blank`] when the title has no meaningful words.
    pub fn suggest(
        id: IdeaId,
        channel: ChannelId,
        title: impl Into<String>,
    ) -> Result<Self, DomainError> {
        let title = title.into().trim().to_owned();
        let fingerprint = Fingerprint::from_title(&title);
        if fingerprint.as_str().is_empty() {
            return Err(DomainError::Blank {
                field: "idea title",
            });
        }
        Ok(Self {
            id,
            channel,
            title,
            fingerprint,
            status: IdeaStatus::Suggested,
        })
    }

    pub const fn id(&self) -> IdeaId {
        self.id
    }

    pub const fn channel(&self) -> ChannelId {
        self.channel
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub const fn fingerprint(&self) -> &Fingerprint {
        &self.fingerprint
    }

    pub const fn status(&self) -> &IdeaStatus {
        &self.status
    }

    /// # Errors
    /// [`DomainError::InvalidTransition`] unless the idea is suggested.
    pub fn approve(&mut self) -> Result<(), DomainError> {
        match self.status {
            IdeaStatus::Suggested => {
                self.status = IdeaStatus::Approved;
                Ok(())
            }
            _ => Err(self.invalid("approve")),
        }
    }

    /// # Errors
    /// [`DomainError::InvalidTransition`] once the idea was used.
    pub fn discard(&mut self) -> Result<(), DomainError> {
        match self.status {
            IdeaStatus::Suggested | IdeaStatus::Approved => {
                self.status = IdeaStatus::Discarded;
                Ok(())
            }
            _ => Err(self.invalid("discard")),
        }
    }

    /// Links the idea to the short produced from it.
    ///
    /// # Errors
    /// [`DomainError::InvalidTransition`] unless the idea is approved.
    pub fn mark_used(&mut self, short: ShortId) -> Result<(), DomainError> {
        match self.status {
            IdeaStatus::Approved => {
                self.status = IdeaStatus::Used { short };
                Ok(())
            }
            _ => Err(self.invalid("mark as used")),
        }
    }

    fn invalid(&self, action: &'static str) -> DomainError {
        DomainError::InvalidTransition {
            aggregate: "idea",
            state: self.status.name(),
            action,
        }
    }
}

/// Folds the accented Latin letters used in pt/es/fr/de to their base letter.
fn fold_accent(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        other => other,
    }
}

/// Returns the first idea in `existing` that covers the same topic as
/// `candidate` (same channel, same fingerprint, different id), whatever its
/// status: a topic already suggested, done or discarded is never suggested again.
pub fn find_duplicate<'a>(
    candidate: &Idea,
    existing: impl IntoIterator<Item = &'a Idea>,
) -> Option<&'a Idea> {
    existing.into_iter().find(|idea| {
        idea.id != candidate.id
            && idea.channel == candidate.channel
            && idea.fingerprint == candidate.fingerprint
    })
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn channel(n: u128) -> ChannelId {
        ChannelId::from_uuid(Uuid::from_u128(n))
    }

    fn idea(n: u128, title: &str) -> Idea {
        Idea::suggest(IdeaId::from_uuid(Uuid::from_u128(n)), channel(1), title).unwrap()
    }

    fn short_id() -> ShortId {
        ShortId::from_uuid(Uuid::from_u128(50))
    }

    #[test]
    fn fingerprint_ignores_case_accents_punctuation_and_articles() {
        assert_eq!(
            Fingerprint::from_title("A Batalha dos Aflitos!"),
            Fingerprint::from_title("batalha   dos aflitos")
        );
        assert_eq!(
            Fingerprint::from_title("Haaland: 5 gols e substituído?").as_str(),
            "haaland 5 gols e substituido"
        );
        assert_eq!(
            Fingerprint::from_title("Ação, Coração — Pênalti").as_str(),
            "acao coracao penalti"
        );
    }

    #[test]
    fn fingerprint_keeps_different_topics_apart() {
        assert_ne!(
            Fingerprint::from_title("Batalha dos Aflitos"),
            Fingerprint::from_title("Batalha de Highbury")
        );
    }

    #[test]
    fn suggest_trims_title_and_starts_suggested() {
        let i = idea(1, "  A Batalha dos Aflitos  ");
        assert_eq!(i.title(), "A Batalha dos Aflitos");
        assert_eq!(i.status(), &IdeaStatus::Suggested);
        assert_eq!(i.fingerprint().as_str(), "batalha dos aflitos");
    }

    #[test]
    fn suggest_rejects_titles_without_meaningful_words() {
        for bad in ["", "   ", "?!", "A o the"] {
            assert_eq!(
                Idea::suggest(IdeaId::from_uuid(Uuid::from_u128(1)), channel(1), bad),
                Err(DomainError::Blank {
                    field: "idea title"
                }),
                "{bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn approved_idea_can_be_used_by_a_short() {
        let mut i = idea(1, "Batalha dos Aflitos");
        i.approve().unwrap();
        i.mark_used(short_id()).unwrap();
        assert_eq!(i.status(), &IdeaStatus::Used { short: short_id() });
    }

    #[test]
    fn suggested_idea_cannot_be_used_before_approval() {
        let mut i = idea(1, "Batalha dos Aflitos");
        assert_eq!(
            i.mark_used(short_id()),
            Err(DomainError::InvalidTransition {
                aggregate: "idea",
                state: "suggested",
                action: "mark as used"
            })
        );
    }

    #[test]
    fn suggested_or_approved_idea_can_be_discarded() {
        let mut a = idea(1, "x y");
        a.discard().unwrap();
        assert_eq!(a.status(), &IdeaStatus::Discarded);

        let mut b = idea(2, "x y");
        b.approve().unwrap();
        b.discard().unwrap();
        assert_eq!(b.status(), &IdeaStatus::Discarded);
    }

    #[test]
    fn used_idea_cannot_be_discarded_or_reapproved() {
        let mut i = idea(1, "Batalha dos Aflitos");
        i.approve().unwrap();
        i.mark_used(short_id()).unwrap();
        assert!(i.discard().is_err());
        assert!(i.approve().is_err());
        assert_eq!(i.status(), &IdeaStatus::Used { short: short_id() });
    }

    // Invariant 6
    #[test]
    fn find_duplicate_matches_same_topic_in_same_channel_whatever_the_status() {
        let mut discarded = idea(1, "A Batalha dos Aflitos");
        discarded.discard().unwrap();
        let other = idea(2, "Haaland 5 gols");
        let existing = [other, discarded.clone()];

        let candidate = idea(3, "batalha dos aflitos!!");
        assert_eq!(find_duplicate(&candidate, &existing), Some(&discarded));
    }

    #[test]
    fn find_duplicate_ignores_itself_and_other_channels() {
        let candidate = idea(1, "Batalha dos Aflitos");
        let other_channel = Idea::suggest(
            IdeaId::from_uuid(Uuid::from_u128(2)),
            channel(2),
            "Batalha dos Aflitos",
        )
        .unwrap();
        let existing = [candidate.clone(), other_channel];
        assert_eq!(find_duplicate(&candidate, &existing), None);
    }
}
