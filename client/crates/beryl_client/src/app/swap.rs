//! Watches for safe moments on the start screen to ask the host to swap to a newly downloaded
//! version of the library (`Request::SwapLibrary`).
//!
//! A safe moment is when the start screen is showing, no sheet is open, no engine game is in
//! progress, no manual table is connected, and `Request::Quit` is not pending. It is checked on
//! the frame a finished match returns to the start screen, and once every [`IDLE_INTERVAL_NS`]
//! while the start screen sits idle with no user input.

use std::path::PathBuf;

use app_client::command::Request;
use app_client::{Client, Input, Screen};
use beryl_session::protocol::Status;
use kit_frame::frame::Wake;
use kit_ui::input::Input as DeviceInput;

/// How long the start screen must sit with no user input before an idle swap check, and how often
/// idle checks repeat: ten seconds, in nanoseconds (the host clock's unit).
pub const IDLE_INTERVAL_NS: u64 = 10_000_000_000;

/// Where [`SwapWatch`] asks which downloaded version is ready and reports whether a game is in
/// progress.
pub trait UpdateSource: Send {
    /// The commit of a complete, verified version on disk, if any.
    fn ready(&self) -> Option<String>;

    /// Tells the updater whether a game is in progress so downloads throttle during play.
    fn set_playing(&self, _playing: bool) {}
}

impl UpdateSource for beryl_update::Signals {
    fn ready(&self) -> Option<String> {
        beryl_update::Signals::ready(self)
    }

    fn set_playing(&self, playing: bool) {
        beryl_update::Signals::set_playing(self, playing);
    }
}

/// Decides when the library may ask the host to swap to a downloaded version.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag tracks one independent condition of the swap state machine"
)]
pub struct SwapWatch {
    source: Box<dyn UpdateSource>,
    /// The commit of the running build; a ready version with this commit is never swapped to.
    running: String,
    /// Path to `current.json`, read only when a ready version is about to be requested so that
    /// commits marked `bad` are skipped.
    current_file: Option<PathBuf>,
    previous_screen: Option<Screen>,
    /// Whether a match has been active or finished since the last return to the start screen.
    seen_game: bool,
    /// Whether a user input arrived since the previous frame.
    saw_input: bool,
    /// Host clock (ns) of the most recent user input, or of the first frame observed.
    last_input: Option<u64>,
    /// Host clock (ns) of the last check performed while safe on the start screen.
    last_check: Option<u64>,
    /// Next host clock at which an idle check is due, or `Wake::Never` when not waiting on Start.
    next_wake: Wake,
    /// Commit queued to be returned once by [`Self::take_request`].
    pending: Option<String>,
    /// Commit already requested, so the same version is never requested twice.
    requested: Option<String>,
    /// Whether `Request::Quit` has been seen or is pending; once set, no swap is ever requested.
    quit: bool,
}

impl SwapWatch {
    /// Starts watching `source` for a ready version whose commit differs from `running` and is
    /// not listed as `bad` in `current_file`.
    #[must_use]
    pub fn new(
        source: Box<dyn UpdateSource>,
        running: impl Into<String>,
        current_file: Option<PathBuf>,
    ) -> Self {
        Self {
            source,
            running: running.into(),
            current_file,
            previous_screen: None,
            seen_game: false,
            saw_input: false,
            last_input: None,
            last_check: None,
            next_wake: Wake::Never,
            pending: None,
            requested: None,
            quit: false,
        }
    }

    /// Notes every input before the client sees it, resetting the idle timer on user input and
    /// remembering when a match finishes.
    pub fn input(&mut self, input: &Input) {
        if is_user_input(input) {
            self.saw_input = true;
        }
        if let Input::Update(update) = input
            && matches!(update.view.status, Status::Over { .. })
        {
            self.seen_game = true;
        }
    }

    /// Notes a client request; `Request::Quit` permanently suppresses swapping.
    pub fn request(&mut self, request: &Request) {
        if matches!(request, Request::Quit) {
            self.quit = true;
            self.pending = None;
            self.next_wake = Wake::Never;
        }
    }

    /// Updates state after a frame at host clock `clock` (ns) and queues `Request::SwapLibrary`
    /// when it is safe and a newer valid version is ready.
    pub fn after(&mut self, client: &Client, clock: u64) {
        if self.quit || client.quit_pending() {
            self.quit = true;
            self.pending = None;
            self.next_wake = Wake::Never;
            return;
        }

        let playing = client.game_in_progress();
        self.source.set_playing(playing);
        if playing {
            self.seen_game = true;
        }

        let had_input = std::mem::take(&mut self.saw_input);
        let last_input = if had_input {
            clock
        } else {
            *self.last_input.get_or_insert(clock)
        };
        self.last_input = Some(last_input);

        let screen = client.screen();
        let match_ended =
            self.seen_game && self.previous_screen == Some(Screen::Game) && screen == Screen::Start;
        self.previous_screen = Some(screen);

        let safe = screen == Screen::Start
            && !client.sheet_open()
            && !playing
            && !client.table_connected();
        if !safe {
            self.last_check = None;
            self.next_wake = Wake::Never;
            return;
        }

        if match_ended {
            self.seen_game = false;
        }

        if self.pending.is_some() {
            self.next_wake = Wake::Never;
            return;
        }

        let idle_due = last_input.saturating_add(IDLE_INTERVAL_NS);
        let next_due = match self.last_check {
            Some(last) => idle_due.max(last.saturating_add(IDLE_INTERVAL_NS)),
            None => idle_due,
        };
        if match_ended || clock >= next_due {
            self.last_check = Some(clock);
            if self.check_ready() {
                self.next_wake = Wake::Never;
            } else {
                self.next_wake = Wake::At(clock.saturating_add(IDLE_INTERVAL_NS));
            }
        } else {
            self.next_wake = Wake::At(next_due);
        }
    }

    /// The `Request::SwapLibrary` queued for the host, once.
    pub fn take_request(&mut self) -> Option<Request> {
        if self.quit {
            self.pending = None;
            return None;
        }
        self.pending.take().map(Request::SwapLibrary)
    }

    /// When the watch next needs a frame so an idle check can run.
    #[must_use]
    pub fn wake(&self) -> Wake {
        self.next_wake
    }

    /// Checks whether `source` reports a ready commit that is not the running one, not already
    /// requested and not marked `bad`, queueing it if so.
    fn check_ready(&mut self) -> bool {
        let Some(commit) = self.source.ready() else {
            return false;
        };
        if commit == self.running
            || self.requested.as_deref() == Some(commit.as_str())
            || self.is_bad(&commit)
        {
            return false;
        }
        self.requested = Some(commit.clone());
        self.pending = Some(commit);
        true
    }

    /// Whether `commit` is listed in `bad` in `current.json`.
    fn is_bad(&self, commit: &str) -> bool {
        let Some(path) = &self.current_file else {
            return false;
        };
        beryl_update::Current::read(path)
            .ok()
            .flatten()
            .is_some_and(|current| current.is_bad(commit))
    }
}

/// Whether `input` is a user interaction that resets the start screen's idle timer.
fn is_user_input(input: &Input) -> bool {
    matches!(
        input,
        Input::Device(
            DeviceInput::Pointer(_)
                | DeviceInput::Key(_)
                | DeviceInput::Nav(_)
                | DeviceInput::Pad(_)
                | DeviceInput::Text(_)
                | DeviceInput::Paste(_)
        )
    )
}
