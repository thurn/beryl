//! Match-time counting for the first-hour rule (`State::match_tenths`) and prompt answer timing
//! (`prompt_answered`).

use std::sync::Arc;
use std::time::Duration;

use app_client::command::SessionCommand;
use kit_frame::frame::Frame;
use vellum_session::protocol::{DecisionId, Status};
use vellum_telemetry::{Clock, Event, Telemetry};

/// One tenth of a minute, in nanoseconds.
const TENTH_MINUTE_NS: u128 = 6_000_000_000;

/// How often an active match's accumulated tenths are persisted to `state.json`.
const SAVE_INTERVAL: Duration = Duration::from_secs(30);

/// Element names of the modal overlays that pause prompt timing while open.
const OVERLAY_NAMES: [&str; 2] = ["bug report", "analytics"];

/// The `app_started` event, sent after the first frame shown: the time to it from the process
/// start ([`super::process_started`]), and the desktop host's launch times where it gave them.
pub(super) fn app_started(last_run_clean: bool) -> Event {
    let ms = super::process_started().elapsed().as_millis();
    let launch = crate::field::launch();
    Event::AppStarted {
        first_frame_ms: u64::try_from(ms).unwrap_or(u64::MAX),
        launch_wait_ms: launch.launch_wait_ms,
        host_ms: launch.host_ms,
        last_run_clean,
    }
}

/// Whether the bug report sheet or the Analytics prompt is drawn in `frame`.
#[must_use]
pub fn overlay_shown(frame: &Frame) -> bool {
    frame
        .resolved
        .iter()
        .rev()
        .any(|element| OVERLAY_NAMES.contains(&frame.name(element.name)))
}

struct OpenPrompt {
    id: DecisionId,
    purpose: &'static str,
    /// When timing began (or restarted after an overlay or suspend closed), or `None` while
    /// paused or after the decision has already been answered.
    shown_at: Option<Duration>,
    answered: bool,
}

/// Tracks cumulative match time (in tenths of a minute) and the open decision's answer timer.
pub(super) struct Timing {
    clock: Arc<dyn Clock>,
    match_tenths: u64,
    saved_tenths: u64,
    remainder_ns: u128,
    in_match: bool,
    suspended: bool,
    running_since: Option<Duration>,
    last_saved: Option<Duration>,
    overlay_open: bool,
    input_kind: &'static str,
    prompt: Option<OpenPrompt>,
}

impl Timing {
    pub(super) fn new(initial_tenths: u64, clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            match_tenths: initial_tenths,
            saved_tenths: initial_tenths,
            remainder_ns: 0,
            in_match: false,
            suspended: false,
            running_since: None,
            last_saved: None,
            overlay_open: false,
            input_kind: "mouse",
            prompt: None,
        }
    }

    pub(super) fn set_input_kind(&mut self, kind: &'static str) {
        self.input_kind = kind;
    }

    /// A live session started or resumed: any previous unfinished match stops counting here so
    /// the new session begins counting from its first active view.
    pub(super) fn game_started(&mut self, telemetry: Option<&Telemetry>, may_save: bool) {
        let now = self.clock.now();
        self.stop_match(now, telemetry, may_save);
        self.prompt = None;
    }

    /// Notes a view's status: starts or stops the match timer, and starts the prompt timer on
    /// the first view that shows a new decision id open.
    pub(super) fn status(
        &mut self,
        status: &Status,
        telemetry: Option<&Telemetry>,
        may_save: bool,
    ) {
        let now = self.clock.now();
        match status {
            Status::Deciding { decision } => {
                self.ensure_match_running(now, telemetry, may_save);
                if self.prompt.as_ref().map(|open| open.id) != Some(decision.id) {
                    let shown_at = (!self.overlay_open && !self.suspended).then_some(now);
                    self.prompt = Some(OpenPrompt {
                        id: decision.id,
                        purpose: decision.prompt.purpose.name(),
                        shown_at,
                        answered: false,
                    });
                }
            }
            Status::Thinking | Status::Playing => {
                self.ensure_match_running(now, telemetry, may_save);
                self.prompt = None;
            }
            Status::Over { .. } | Status::Stopped | Status::Free => {
                self.stop_match(now, telemetry, may_save);
                self.prompt = None;
            }
        }
    }

    /// A game ended: stops counting match time and saves any accumulated tenths.
    pub(super) fn game_over(&mut self, telemetry: Option<&Telemetry>, may_save: bool) {
        let now = self.clock.now();
        self.stop_match(now, telemetry, may_save);
        self.prompt = None;
    }

    /// The app was suspended (a phone moved to the background): stops counting match time,
    /// pauses any open prompt timer, and persists accumulated tenths before the OS may kill it.
    pub(super) fn suspended(&mut self, telemetry: Option<&Telemetry>, may_save: bool) {
        let now = self.clock.now();
        self.accumulate(now, telemetry);
        self.running_since = None;
        self.suspended = true;
        if let Some(prompt) = &mut self.prompt {
            prompt.shown_at = None;
        }
        self.save_if_dirty(now, telemetry, may_save);
    }

    /// The app resumed from suspension: resumes match counting and restarts any paused prompt
    /// timer unless a modal overlay is up.
    pub(super) fn resumed(&mut self) {
        let now = self.clock.now();
        self.suspended = false;
        if self.in_match && self.running_since.is_none() {
            self.running_since = Some(now);
            if self.last_saved.is_none() {
                self.last_saved = Some(now);
            }
        }
        if !self.overlay_open
            && let Some(prompt) = &mut self.prompt
            && !prompt.answered
            && prompt.shown_at.is_none()
        {
            prompt.shown_at = Some(now);
        }
    }

    /// Updates whether the bug sheet or Analytics prompt is up. Opening it stops timing the open
    /// prompt; closing it restarts the timer from now.
    pub(super) fn set_overlay(&mut self, open: bool) {
        if self.overlay_open == open {
            return;
        }
        self.overlay_open = open;
        let now = self.clock.now();
        if let Some(prompt) = &mut self.prompt
            && !prompt.answered
        {
            if open {
                prompt.shown_at = None;
            } else if !self.suspended {
                prompt.shown_at = Some(now);
            }
        }
    }

    /// Advances match time on a frame and persists `state.json` every [`SAVE_INTERVAL`].
    pub(super) fn tick(&mut self, telemetry: Option<&Telemetry>, may_save: bool) {
        let now = self.clock.now();
        self.accumulate(now, telemetry);
        self.maybe_save(now, telemetry, may_save);
    }

    /// Notes a command sent to the live session: when `Choose`, `Click` or `PassOn` answers the
    /// open decision, sends `prompt_answered` with the elapsed time and input kind.
    pub(super) fn command(
        &mut self,
        command: &SessionCommand,
        telemetry: Option<&Telemetry>,
        may_save: bool,
    ) {
        let decision = match command {
            SessionCommand::Choose(request) => request.decision,
            SessionCommand::Click(request) => request.decision,
            SessionCommand::PassOn(decision) => *decision,
            _ => return,
        };
        let now = self.clock.now();
        self.accumulate(now, telemetry);
        self.maybe_save(now, telemetry, may_save);
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        if prompt.id != decision || prompt.answered {
            return;
        }
        prompt.answered = true;
        let Some(shown_at) = prompt.shown_at.take() else {
            return;
        };
        let Some(telemetry) = telemetry else {
            return;
        };
        let answer_ms = u64::try_from(now.saturating_sub(shown_at).as_millis()).unwrap_or(u64::MAX);
        telemetry.record(&Event::PromptAnswered {
            purpose: prompt.purpose.to_owned(),
            answer_ms,
            input_kind: self.input_kind.to_owned(),
        });
    }

    /// The app is exiting: stops counting match time and persists any unsaved tenths.
    pub(super) fn exiting(&mut self, telemetry: Option<&Telemetry>, may_save: bool) {
        let now = self.clock.now();
        self.stop_match(now, telemetry, may_save);
        self.prompt = None;
    }

    fn ensure_match_running(
        &mut self,
        now: Duration,
        telemetry: Option<&Telemetry>,
        may_save: bool,
    ) {
        if self.in_match {
            self.accumulate(now, telemetry);
            self.maybe_save(now, telemetry, may_save);
        } else {
            self.in_match = true;
            if !self.suspended {
                self.running_since = Some(now);
            }
            self.last_saved = Some(now);
        }
    }

    fn stop_match(&mut self, now: Duration, telemetry: Option<&Telemetry>, may_save: bool) {
        self.accumulate(now, telemetry);
        self.running_since = None;
        self.in_match = false;
        self.save_if_dirty(now, telemetry, may_save);
    }

    fn accumulate(&mut self, now: Duration, telemetry: Option<&Telemetry>) {
        let Some(since) = self.running_since else {
            return;
        };
        let elapsed_ns = now.saturating_sub(since).as_nanos();
        self.running_since = Some(now);
        let total_ns = self.remainder_ns.saturating_add(elapsed_ns);
        let added = u64::try_from(total_ns / TENTH_MINUTE_NS).unwrap_or(u64::MAX);
        self.remainder_ns = total_ns % TENTH_MINUTE_NS;
        if added > 0 {
            self.match_tenths = self.match_tenths.saturating_add(added);
            if let Some(telemetry) = telemetry {
                telemetry.set_match_tenths(self.match_tenths);
            }
        }
    }

    fn maybe_save(&mut self, now: Duration, telemetry: Option<&Telemetry>, may_save: bool) {
        if self.match_tenths != self.saved_tenths
            && self
                .last_saved
                .is_none_or(|last| now.saturating_sub(last) >= SAVE_INTERVAL)
        {
            self.save_if_dirty(now, telemetry, may_save);
        }
    }

    fn save_if_dirty(&mut self, now: Duration, telemetry: Option<&Telemetry>, may_save: bool) {
        if self.match_tenths == self.saved_tenths || !may_save {
            return;
        }
        let Some(telemetry) = telemetry else {
            return;
        };
        if let Err(error) = telemetry.save_match_tenths(self.match_tenths) {
            eprintln!("vellum: the telemetry state could not be saved: {error}");
            return;
        }
        self.saved_tenths = self.match_tenths;
        self.last_saved = Some(now);
    }
}
