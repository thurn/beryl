//! Reports an AI that stopped answering. A search thread once panicked while the other search
//! threads waited for its work; the game's thread waited for the search, and the player saw the
//! AI thinking until they quit the app. The panic reached Sentry, but nothing said that the
//! game had frozen, and the freeze watchdog (`vellum_telemetry::hang`) times only the host's
//! calls into the library, which went on returning.
//!
//! Each decision the AI makes changes the game, so the session sends a new view after each. A
//! live view that says the AI is thinking ([`Status::Thinking`]) and is followed by no other
//! for [`AI_SILENT_AFTER`] means the AI has stopped answering: the feed sends one Sentry
//! warning, "Vellum AI stopped answering", with the game's replay
//! ([`vellum_telemetry::Telemetry::report_warning`]), once per silence.

use std::sync::Arc;
use std::time::Duration;

use app_client::Input;
use kit_ui::input::{Input as DeviceInput, Lifecycle};
use vellum_session::protocol::Status;
use vellum_telemetry::Clock;

/// How long the AI may go without answering before the game counts as frozen. The deepest
/// search of a two-player game takes a few seconds on a loaded Mac, so a minute is never a
/// slow decision.
pub const AI_SILENT_AFTER: Duration = Duration::from_secs(60);

/// When the AI began its current wait for an answer, and whether that wait was reported.
pub(super) struct Silence {
    clock: Arc<dyn Clock>,
    /// The clock when the latest view, which says the AI is thinking, arrived; `None` while the
    /// latest view says anything else, or no game runs.
    since: Option<Duration>,
    reported: bool,
}

impl Silence {
    pub(super) fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            since: None,
            reported: false,
        }
    }

    /// Notes what `input` says about the AI: a view starts the wait anew or ends it, a game
    /// that stopped ends it, and a phone's app that resumes starts it again from now, since the
    /// AI was paused with the app.
    pub(super) fn input(&mut self, input: &Input) {
        match input {
            Input::Update(update) => {
                let thinking = matches!(update.view.status, Status::Thinking);
                self.since = thinking.then(|| self.clock.now());
                self.reported = false;
            }
            Input::GameStopped(_) => self.since = None,
            Input::Device(DeviceInput::Lifecycle(Lifecycle::Resumed)) if self.since.is_some() => {
                self.since = Some(self.clock.now());
            }
            _ => {}
        }
    }

    /// How long the AI has gone without answering, the first time that passes
    /// [`AI_SILENT_AFTER`] in the current wait.
    pub(super) fn passed(&mut self) -> Option<Duration> {
        let silent = self.clock.now().saturating_sub(self.since?);
        if self.reported || silent < AI_SILENT_AFTER {
            return None;
        }
        self.reported = true;
        Some(silent)
    }
}
