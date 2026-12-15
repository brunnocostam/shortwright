//! The `Short` aggregate and its lifecycle.
//!
//! Each [`ShortState`] variant carries only the data that is valid in that
//! state: a `Producing` short always has an approved script, a `PreviewReady`
//! short always has a render, and so on. Transitions are methods that either
//! move to the next state or return a typed [`DomainError`] and leave the short
//! unchanged.

use std::time::Duration;

use crate::{ChannelId, DomainError, Script, ShortId};

/// Reference to a rendered video file produced by the renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderRef(pub String);

/// Identifier returned by the publisher (e.g. a `YouTube` video id).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedVideoId(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortState {
    Draft,
    ScriptReady {
        script: Script,
    },
    ScriptApproved {
        script: Script,
    },
    Producing {
        script: Script,
    },
    ProductionFailed {
        script: Script,
        reason: String,
    },
    PreviewReady {
        script: Script,
        render: RenderRef,
    },
    PreviewApproved {
        script: Script,
        render: RenderRef,
    },
    Uploading {
        script: Script,
        render: RenderRef,
    },
    UploadFailed {
        script: Script,
        render: RenderRef,
        reason: String,
    },
    Published {
        script: Script,
        render: RenderRef,
        video: PublishedVideoId,
    },
}

impl ShortState {
    /// Stable, human-readable name used in errors and logs.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::ScriptReady { .. } => "script ready",
            Self::ScriptApproved { .. } => "script approved",
            Self::Producing { .. } => "producing",
            Self::ProductionFailed { .. } => "production failed",
            Self::PreviewReady { .. } => "preview ready",
            Self::PreviewApproved { .. } => "preview approved",
            Self::Uploading { .. } => "uploading",
            Self::UploadFailed { .. } => "upload failed",
            Self::Published { .. } => "published",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Short {
    id: ShortId,
    channel: ChannelId,
    max_duration: Duration,
    state: ShortState,
}

impl Short {
    /// Creates a new short in [`ShortState::Draft`].
    pub fn new(id: ShortId, channel: ChannelId, max_duration: Duration) -> Self {
        Self {
            id,
            channel,
            max_duration,
            state: ShortState::Draft,
        }
    }

    pub const fn id(&self) -> ShortId {
        self.id
    }

    pub const fn channel(&self) -> ChannelId {
        self.channel
    }

    pub const fn max_duration(&self) -> Duration {
        self.max_duration
    }

    pub const fn state(&self) -> &ShortState {
        &self.state
    }

    /// Attaches a generated script. Allowed from `Draft` and `ScriptReady`
    /// (regeneration replaces the previous draft).
    ///
    /// # Errors
    /// [`DomainError::InvalidTransition`] from any other state.
    pub fn attach_script(&mut self, script: Script) -> Result<(), DomainError> {
        match self.state {
            ShortState::Draft | ShortState::ScriptReady { .. } => {
                self.state = ShortState::ScriptReady { script };
                Ok(())
            }
            _ => Err(self.invalid("attach a script")),
        }
    }

    /// Discards the generated script and goes back to `Draft`.
    ///
    /// # Errors
    /// [`DomainError::InvalidTransition`] unless the short is `ScriptReady`.
    pub fn reject_script(&mut self) -> Result<(), DomainError> {
        match self.state {
            ShortState::ScriptReady { .. } => {
                self.state = ShortState::Draft;
                Ok(())
            }
            _ => Err(self.invalid("reject the script")),
        }
    }

    /// Approves the script. Invariants: it has at least one source and fits
    /// the maximum duration.
    ///
    /// # Errors
    /// [`DomainError::ScriptWithoutSources`], [`DomainError::ScriptTooLong`] or
    /// [`DomainError::InvalidTransition`].
    pub fn approve_script(&mut self) -> Result<(), DomainError> {
        let ShortState::ScriptReady { script } = &self.state else {
            return Err(self.invalid("approve the script"));
        };
        if script.sources().is_empty() {
            return Err(DomainError::ScriptWithoutSources);
        }
        let estimated = script.estimated_duration();
        if estimated > self.max_duration {
            return Err(DomainError::ScriptTooLong {
                estimated,
                limit: self.max_duration,
            });
        }
        self.state = ShortState::ScriptApproved {
            script: script.clone(),
        };
        Ok(())
    }

    /// Replaces the script after approval. Invalidates everything produced
    /// downstream (render, preview approval): the short needs a new approval.
    ///
    /// # Errors
    /// [`DomainError::InvalidTransition`] once upload has started.
    pub fn edit_script(&mut self, script: Script) -> Result<(), DomainError> {
        match self.state {
            ShortState::ScriptApproved { .. }
            | ShortState::ProductionFailed { .. }
            | ShortState::PreviewReady { .. }
            | ShortState::PreviewApproved { .. } => {
                self.state = ShortState::ScriptReady { script };
                Ok(())
            }
            _ => Err(self.invalid("edit the script")),
        }
    }

    /// # Errors
    /// [`DomainError::InvalidTransition`] unless the script is approved.
    pub fn start_production(&mut self) -> Result<(), DomainError> {
        let ShortState::ScriptApproved { script } = &self.state else {
            return Err(self.invalid("start production"));
        };
        self.state = ShortState::Producing {
            script: script.clone(),
        };
        Ok(())
    }

    /// # Errors
    /// [`DomainError::InvalidTransition`] unless the short is `Producing`.
    pub fn fail_production(&mut self, reason: impl Into<String>) -> Result<(), DomainError> {
        let ShortState::Producing { script } = &self.state else {
            return Err(self.invalid("fail production"));
        };
        self.state = ShortState::ProductionFailed {
            script: script.clone(),
            reason: reason.into(),
        };
        Ok(())
    }

    /// # Errors
    /// [`DomainError::InvalidTransition`] unless production failed.
    pub fn retry_production(&mut self) -> Result<(), DomainError> {
        let ShortState::ProductionFailed { script, .. } = &self.state else {
            return Err(self.invalid("retry production"));
        };
        self.state = ShortState::Producing {
            script: script.clone(),
        };
        Ok(())
    }

    /// # Errors
    /// [`DomainError::InvalidTransition`] unless the short is `Producing`.
    pub fn complete_production(&mut self, render: RenderRef) -> Result<(), DomainError> {
        let ShortState::Producing { script } = &self.state else {
            return Err(self.invalid("complete production"));
        };
        self.state = ShortState::PreviewReady {
            script: script.clone(),
            render,
        };
        Ok(())
    }

    /// Rejects the preview and goes back to `ScriptApproved`, dropping the render.
    ///
    /// # Errors
    /// [`DomainError::InvalidTransition`] unless the preview is ready.
    pub fn reject_preview(&mut self) -> Result<(), DomainError> {
        let ShortState::PreviewReady { script, .. } = &self.state else {
            return Err(self.invalid("reject the preview"));
        };
        self.state = ShortState::ScriptApproved {
            script: script.clone(),
        };
        Ok(())
    }

    /// # Errors
    /// [`DomainError::InvalidTransition`] unless the preview is ready.
    pub fn approve_preview(&mut self) -> Result<(), DomainError> {
        let ShortState::PreviewReady { script, render } = &self.state else {
            return Err(self.invalid("approve the preview"));
        };
        self.state = ShortState::PreviewApproved {
            script: script.clone(),
            render: render.clone(),
        };
        Ok(())
    }

    /// Starts (or retries) the upload. Only an approved preview can be uploaded.
    ///
    /// # Errors
    /// [`DomainError::InvalidTransition`] unless the preview is approved or the
    /// previous upload failed.
    pub fn start_upload(&mut self) -> Result<(), DomainError> {
        let (ShortState::PreviewApproved { script, render }
        | ShortState::UploadFailed { script, render, .. }) = &self.state
        else {
            return Err(self.invalid("start upload"));
        };
        self.state = ShortState::Uploading {
            script: script.clone(),
            render: render.clone(),
        };
        Ok(())
    }

    /// # Errors
    /// [`DomainError::InvalidTransition`] unless the short is `Uploading`.
    pub fn fail_upload(&mut self, reason: impl Into<String>) -> Result<(), DomainError> {
        let ShortState::Uploading { script, render } = &self.state else {
            return Err(self.invalid("fail upload"));
        };
        self.state = ShortState::UploadFailed {
            script: script.clone(),
            render: render.clone(),
            reason: reason.into(),
        };
        Ok(())
    }

    /// # Errors
    /// [`DomainError::InvalidTransition`] unless the short is `Uploading`.
    pub fn mark_published(&mut self, video: PublishedVideoId) -> Result<(), DomainError> {
        let ShortState::Uploading { script, render } = &self.state else {
            return Err(self.invalid("mark as published"));
        };
        self.state = ShortState::Published {
            script: script.clone(),
            render: render.clone(),
            video,
        };
        Ok(())
    }

    fn invalid(&self, action: &'static str) -> DomainError {
        DomainError::InvalidTransition {
            aggregate: "short",
            state: self.state.name(),
            action,
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::{Scene, SceneKind, Source, SourceUrl};

    const LIMIT: Duration = Duration::from_secs(60);

    fn new_short() -> Short {
        Short::new(
            ShortId::from_uuid(Uuid::from_u128(1)),
            ChannelId::from_uuid(Uuid::from_u128(2)),
            LIMIT,
        )
    }

    fn source() -> Source {
        Source {
            url: SourceUrl::parse("https://pt.wikipedia.org/wiki/Batalha_dos_Aflitos").unwrap(),
            title: "Batalha dos Aflitos".into(),
        }
    }

    fn script_with(words: usize, sources: Vec<Source>) -> Script {
        Script::new(
            "Hook",
            vec![Scene {
                kind: SceneKind::new("TitleCard").unwrap(),
                narration: "palavra ".repeat(words),
                visual_query: String::new(),
            }],
            sources,
        )
        .unwrap()
    }

    fn valid_script() -> Script {
        script_with(40, vec![source()])
    }

    fn render() -> RenderRef {
        RenderRef("renders/1.mp4".into())
    }

    fn short_in_preview_ready() -> Short {
        let mut s = new_short();
        s.attach_script(valid_script()).unwrap();
        s.approve_script().unwrap();
        s.start_production().unwrap();
        s.complete_production(render()).unwrap();
        s
    }

    fn short_uploading() -> Short {
        let mut s = short_in_preview_ready();
        s.approve_preview().unwrap();
        s.start_upload().unwrap();
        s
    }

    #[test]
    fn new_short_starts_as_draft() {
        let s = new_short();
        assert_eq!(s.state(), &ShortState::Draft);
        assert_eq!(s.id(), ShortId::from_uuid(Uuid::from_u128(1)));
    }

    #[test]
    fn happy_path_reaches_published() {
        let mut s = short_uploading();
        s.mark_published(PublishedVideoId("yt123".into())).unwrap();
        assert!(matches!(
            s.state(),
            ShortState::Published { video, .. } if video.0 == "yt123"
        ));
    }

    #[test]
    fn regenerating_a_ready_script_replaces_it() {
        let mut s = new_short();
        s.attach_script(script_with(10, vec![source()])).unwrap();
        s.attach_script(valid_script()).unwrap();
        assert_eq!(
            s.state(),
            &ShortState::ScriptReady {
                script: valid_script()
            }
        );
    }

    #[test]
    fn rejecting_a_script_goes_back_to_draft() {
        let mut s = new_short();
        s.attach_script(valid_script()).unwrap();
        s.reject_script().unwrap();
        assert_eq!(s.state(), &ShortState::Draft);
    }

    // Invariant 1
    #[test]
    fn script_without_sources_cannot_be_approved() {
        let mut s = new_short();
        s.attach_script(script_with(40, vec![])).unwrap();
        assert_eq!(s.approve_script(), Err(DomainError::ScriptWithoutSources));
        assert!(matches!(s.state(), ShortState::ScriptReady { .. }));
    }

    // Invariant 2
    #[test]
    fn script_longer_than_limit_cannot_be_approved() {
        let mut s = new_short();
        // 1 (hook) + 160 words = 161 / 2.5 = 64.4 s > 60 s
        s.attach_script(script_with(160, vec![source()])).unwrap();
        assert!(matches!(
            s.approve_script(),
            Err(DomainError::ScriptTooLong { limit: LIMIT, .. })
        ));
        assert!(matches!(s.state(), ShortState::ScriptReady { .. }));
    }

    #[test]
    fn production_cannot_start_before_script_approval() {
        let mut s = new_short();
        s.attach_script(valid_script()).unwrap();
        assert_eq!(
            s.start_production(),
            Err(DomainError::InvalidTransition {
                aggregate: "short",
                state: "script ready",
                action: "start production"
            })
        );
    }

    #[test]
    fn failed_production_can_be_retried() {
        let mut s = new_short();
        s.attach_script(valid_script()).unwrap();
        s.approve_script().unwrap();
        s.start_production().unwrap();
        s.fail_production("ffmpeg exited with 1").unwrap();
        assert!(matches!(
            s.state(),
            ShortState::ProductionFailed { reason, .. } if reason == "ffmpeg exited with 1"
        ));
        s.retry_production().unwrap();
        assert!(matches!(s.state(), ShortState::Producing { .. }));
    }

    #[test]
    fn rejecting_preview_drops_render_and_keeps_approved_script() {
        let mut s = short_in_preview_ready();
        s.reject_preview().unwrap();
        assert_eq!(
            s.state(),
            &ShortState::ScriptApproved {
                script: valid_script()
            }
        );
    }

    // Invariant 4
    #[test]
    fn upload_requires_approved_preview() {
        let mut s = short_in_preview_ready();
        assert_eq!(
            s.start_upload(),
            Err(DomainError::InvalidTransition {
                aggregate: "short",
                state: "preview ready",
                action: "start upload"
            })
        );
    }

    // Invariant 5
    #[test]
    fn editing_script_after_preview_invalidates_downstream() {
        let mut s = short_in_preview_ready();
        s.approve_preview().unwrap();
        let edited = script_with(30, vec![source()]);
        s.edit_script(edited.clone()).unwrap();
        assert_eq!(s.state(), &ShortState::ScriptReady { script: edited });
    }

    #[test]
    fn script_cannot_be_edited_once_upload_started() {
        let mut s = short_uploading();
        assert!(matches!(
            s.edit_script(valid_script()),
            Err(DomainError::InvalidTransition {
                state: "uploading",
                ..
            })
        ));
    }

    #[test]
    fn failed_upload_can_be_retried() {
        let mut s = short_uploading();
        s.fail_upload("quota exceeded").unwrap();
        s.start_upload().unwrap();
        assert!(matches!(s.state(), ShortState::Uploading { .. }));
    }

    #[test]
    fn invalid_transition_leaves_state_unchanged() {
        let mut s = new_short();
        let before = s.clone();
        assert!(s.approve_preview().is_err());
        assert!(s.mark_published(PublishedVideoId("x".into())).is_err());
        assert_eq!(s, before);
    }
}
