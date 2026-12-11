//! Match-time counting for the first-hour rule (`State::match_tenths`) and prompt answer timing
//! (`prompt_answered`), and the two Sentry warnings about a decision: "Vellum player delegated a
//! decision" when the player sends `Delegate`, and "Vellum decision looks stuck" for a viewer
//! decision that stayed open for [`STUCK_AFTER`] of foreground time through [`STUCK_PRESSES`] or
//! more presses that did not close it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use app_client::command::SessionCommand;
use kit_frame::frame::Frame;
use vellum_protocol::prompt::shape_name;
use vellum_session::protocol::{DecisionId, Status};
use vellum_telemetry::{Clock, Event, Telemetry};

/// One tenth of a minute, in nanoseconds.
const TENTH_MINUTE_NS: u128 = 6_000_000_000;

/// How often an active match's accumulated tenths are persisted to `state.json`.
const SAVE_INTERVAL: Duration = Duration::from_secs(30);

/// The warning written when the player sends `Delegate`.
const DELEGATED: &str = "Vellum player delegated a decision";

/// The warning written for a decision that looks stuck.
const STUCK: &str = "Vellum decision looks stuck";

/// How long one viewer decision must stay open, in foreground time, to look stuck.
const STUCK_AFTER: Duration = Duration::from_secs(120);

/// How many presses (answers sent for the decision that left it open) a stuck decision has had.
const STUCK_PRESSES: u32 = 8;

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
    /// The prompt's shape as the wire names it, or `candidates` where the session holds none.
    shape: &'static str,
    /// Foreground time the decision has been open: the time before `foreground_since`.
    foreground: Duration,
    /// When the decision last became visible and unpaused, or `None` while an overlay or a
    /// suspension hides it. Unlike `shown_at`, a press does not stop this.
    foreground_since: Option<Duration>,
    /// Answers sent for this decision. The decision closing replaces the prompt, so each is one
    /// that did not close it.
    presses: u32,
    /// Whether the stuck warning has been written for this decision.
    stuck_sent: bool,
    /// When timing began (or restarted after an overlay or suspend closed), or `None` while
    /// paused or after the decision has already been answered.
    shown_at: Option<Duration>,
    answered: bool,
}

impl OpenPrompt {
    /// Stops counting foreground time at `now`.
    fn pause(&mut self, now: Duration) {
        if let Some(since) = self.foreground_since.take() {
            self.foreground += now.saturating_sub(since);
        }
    }

    /// Foreground time the decision has been open at `now`.
    fn open_for(&self, now: Duration) -> Duration {
        self.foreground
            + self
                .foreground_since
                .map_or(Duration::ZERO, |since| now.saturating_sub(since))
    }

    /// The tags of a warning about this decision: its prompt's shape and purpose.
    fn tags(&self) -> BTreeMap<String, String> {
        [
            ("shape".to_owned(), self.shape.to_owned()),
            ("purpose".to_owned(), self.purpose.to_owned()),
        ]
        .into()
    }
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
                        shape: decision
                            .prompt
                            .body
                            .shape()
                            .map_or("candidates", shape_name),
                        foreground: Duration::ZERO,
                        foreground_since: shown_at,
                        presses: 0,
                        stuck_sent: false,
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
            prompt.pause(now);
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
        {
            prompt.foreground_since.get_or_insert(now);
            if !prompt.answered && prompt.shown_at.is_none() {
                prompt.shown_at = Some(now);
            }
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
        if let Some(prompt) = &mut self.prompt {
            if open {
                prompt.pause(now);
            } else if !self.suspended {
                prompt.foreground_since.get_or_insert(now);
            }
            if !prompt.answered {
                if open {
                    prompt.shown_at = None;
                } else if !self.suspended {
                    prompt.shown_at = Some(now);
                }
            }
        }
    }

    /// Advances match time on a frame and persists `state.json` every [`SAVE_INTERVAL`].
    pub(super) fn tick(&mut self, telemetry: Option<&Telemetry>, may_save: bool) {
        let now = self.clock.now();
        self.accumulate(now, telemetry);
        self.maybe_save(now, telemetry, may_save);
        self.check_stuck(now, telemetry);
    }

    /// Writes the stuck warning, once, for an open decision that has had [`STUCK_PRESSES`] or more
    /// presses and has been open for [`STUCK_AFTER`] of foreground time.
    fn check_stuck(&mut self, now: Duration, telemetry: Option<&Telemetry>) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        if prompt.stuck_sent || prompt.presses < STUCK_PRESSES || prompt.open_for(now) < STUCK_AFTER
        {
            return;
        }
        prompt.stuck_sent = true;
        if let Some(telemetry) = telemetry {
            telemetry.report_warning(STUCK, prompt.tags());
        }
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
            SessionCommand::PassOn(decision) | SessionCommand::Delegate(decision) => *decision,
            _ => return,
        };
        let now = self.clock.now();
        self.accumulate(now, telemetry);
        self.maybe_save(now, telemetry, may_save);
        let delegated = matches!(command, SessionCommand::Delegate(_));
        if let Some(prompt) = &mut self.prompt
            && prompt.id == decision
        {
            if delegated {
                // A delegation is the player's way out, not a press on the prompt.
                if let Some(telemetry) = telemetry {
                    telemetry.report_warning(DELEGATED, prompt.tags());
                }
            } else {
                prompt.presses = prompt.presses.saturating_add(1);
            }
        }
        self.check_stuck(now, telemetry);
        if delegated {
            return;
        }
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
