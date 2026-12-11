//! Watches for safe moments on the start screen to ask the host to swap to a newly downloaded
//! version of the library (`Request::SwapLibrary`), and tells the client while an update is on
//! its way (`Input::Updating`).
//!
//! A safe moment is when the start screen is showing, no sheet is open, no engine game is in
//! progress, no manual table is connected, and `Request::Quit` is not pending. A ready version is
//! requested at the first safe frame: the start screen says it is updating while the version
//! downloads, and the handoff keeps the screen's form and focus across the swap, so the player
//! loses nothing by the swap happening while they look at it. The updater wakes the app when a
//! download starts or ends and when a version becomes ready, so the watch needs no timer for it.
//!
//! A manual table refused for a version mismatch (`Input::VersionMismatch`) also starts a check:
//! the watch asks the updater to poll now. If the updater downloads a newer version, the watch
//! tells the client it is updating (`UpdateCheck::Updating`) and requests the swap as soon as no
//! table is connected, on the start screen or in the table's lobby. If the poll finds nothing
//! newer, or does not finish within [`MISMATCH_CHECK_NS`], it tells the client so
//! (`UpdateCheck::Current`) and the version message stays.
//!
//! During an engine game, a ready version is checked against the game's save and swapped to at
//! a turn's beginning when it resumes the game exactly as it was played ([`check`]).
//!
//! Idle checks, once every [`IDLE_INTERVAL_NS`] while the start screen sits with no user input,
//! tell the updater to install a newer desktop host it has ready (`UpdateSource::install_host`),
//! which takes effect at the next launch, and the watch counts the installs that failed for
//! telemetry ([`SwapWatch::take_host_failures`]).

use std::path::PathBuf;

use app_client::command::Request;
use app_client::{Client, Input, Screen, UpdateCheck};
use kit_frame::frame::Wake;
use kit_ui::input::Input as DeviceInput;
use vellum_session::protocol::Status;

pub mod check;

use check::{InGame, Moment};

/// How long the start screen must sit with no user input before an idle check installs a ready
/// host, and how often idle checks repeat: ten seconds, in nanoseconds (the host clock's unit).
pub const IDLE_INTERVAL_NS: u64 = 10_000_000_000;

/// The handoff key that holds the release number of the library that wrote it.
pub const HANDOFF_SERIAL: &str = "serial";

/// How long after a version mismatch the watch waits for the updater's poll to finish when it
/// is not downloading a newer version: a minute, in nanoseconds. An update host that does not
/// answer leaves the version message showing after this.
pub const MISMATCH_CHECK_NS: u64 = 60_000_000_000;

/// How often the watch looks at the updater while a version mismatch's check runs: a second,
/// in nanoseconds.
const MISMATCH_POLL_NS: u64 = 1_000_000_000;

/// Where [`SwapWatch`] asks which downloaded version is ready and reports whether a game is in
/// progress.
pub trait UpdateSource: Send {
    /// The commit of a complete, verified version on disk, if any.
    fn ready(&self) -> Option<String>;

    /// Tells the updater whether a game is in progress so downloads throttle during play.
    fn set_playing(&self, _playing: bool) {}

    /// Asks the updater to poll now rather than at its next interval.
    fn check_now(&self) {}

    /// How many polls have finished, whatever their outcome.
    fn polls(&self) -> u64 {
        0
    }

    /// Whether the updater is downloading a newer version now.
    fn fetching(&self) -> bool {
        false
    }

    /// Whether a newer desktop host is downloaded and verified, waiting for a safe moment.
    fn host_ready(&self) -> bool {
        false
    }

    /// Says this is a safe moment to install the ready host.
    fn install_host(&self) {}

    /// How many host installs have failed in this run.
    fn host_failures(&self) -> u64 {
        0
    }
}

impl UpdateSource for vellum_update::Signals {
    fn ready(&self) -> Option<String> {
        vellum_update::Signals::ready(self)
    }

    fn set_playing(&self, playing: bool) {
        vellum_update::Signals::set_playing(self, playing);
    }

    fn check_now(&self) {
        vellum_update::Signals::check_now(self);
    }

    fn polls(&self) -> u64 {
        vellum_update::Signals::polls(self)
    }

    fn fetching(&self) -> bool {
        vellum_update::Signals::fetching(self)
    }

    fn host_ready(&self) -> bool {
        vellum_update::Signals::host_ready(self)
    }

    fn install_host(&self) {
        vellum_update::Signals::install_host(self);
    }

    fn host_failures(&self) -> u64 {
        vellum_update::Signals::host_failures(self)
    }
}

/// What the client was last told about an update on its way.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Told {
    Idle,
    Updating,
}

/// The check a version mismatch started.
struct Mismatch {
    /// The updater's poll count when the check was asked for.
    polls: u64,
    /// Host clock (ns) of the first frame after the mismatch.
    since: Option<u64>,
    /// Whether the client has been told that the app is updating.
    announced: bool,
}

/// Decides when the library may ask the host to swap to a downloaded version.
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
    /// The updater check that a manual table's version mismatch started, until it ends.
    mismatch: Option<Mismatch>,
    /// What the client is to be told about that check, returned by [`Self::take_inputs`].
    inputs: Vec<Input>,
    /// The updater's count of failed host installs that [`Self::take_host_failures`] has seen.
    host_failures: u64,
    /// What the client was last told by `Input::Updating`.
    told: Told,
    /// The running version's release number (its manifest's serial), or zero when unknown.
    serial: u64,
    /// A ready commit already looked up in `current.json`, and whether it is listed as `bad`
    /// there, so the file is read once per commit rather than on every frame.
    checked: Option<(String, bool)>,
    /// The watch that swaps in the middle of an engine game, when the host can run the check.
    in_game: Option<InGame>,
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
            mismatch: None,
            inputs: Vec::new(),
            host_failures: 0,
            told: Told::Idle,
            checked: None,
            serial: 0,
            in_game: None,
        }
    }

    /// The same watch, also swapping in the middle of an engine game through `in_game`.
    #[must_use]
    pub fn with_in_game(mut self, in_game: InGame) -> Self {
        self.in_game = Some(in_game);
        self
    }

    /// The same watch, for a running version whose release number is `serial`.
    #[must_use]
    pub fn with_serial(mut self, serial: u64) -> Self {
        self.serial = serial;
        self
    }

    /// Writes the running version's release number into the handoff to the next library, which
    /// says it updated only when its own number is higher. The host starts the previous version
    /// again with the same handoff when the new one fails to load, and that version must not
    /// say it updated.
    pub fn handoff(&self, handoff: &mut serde_json::Map<String, serde_json::Value>) {
        if self.serial > 0 {
            handoff.insert(HANDOFF_SERIAL.to_owned(), self.serial.into());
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
        if matches!(input, Input::VersionMismatch(_)) && self.mismatch.is_none() && !self.quit {
            self.mismatch = Some(Mismatch {
                polls: self.source.polls(),
                since: None,
                announced: false,
            });
            self.source.check_now();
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
        self.tell_updating();

        if self.mismatch.is_some() {
            self.follow_mismatch(client, clock);
            return;
        }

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
            self.next_wake = if playing
                && screen == Screen::Game
                && !client.sheet_open()
                && !client.table_connected()
            {
                self.in_game(client, clock)
            } else {
                Wake::Never
            };
            return;
        }

        if match_ended {
            self.seen_game = false;
        }

        if self.pending.is_some() || self.check_ready() {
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
            if self.source.host_ready() {
                self.source.install_host();
            }
            self.next_wake = Wake::At(clock.saturating_add(IDLE_INTERVAL_NS));
        } else {
            self.next_wake = Wake::At(next_due);
        }
    }

    /// Follows the in-game watch at a frame of an engine game at host clock `clock` (ns), queues
    /// the swap it allows, and returns when it next wants a frame.
    fn in_game(&mut self, client: &Client, clock: u64) -> Wake {
        let Some(view) = client.game_view() else {
            return Wake::Never;
        };
        let moment = Moment {
            turn: view.turn.number,
            deciding: matches!(view.status, Status::Deciding { .. }),
        };
        if self.in_game.is_none() {
            return Wake::Never;
        }
        let Some(commit) = self.newer() else {
            return Wake::Never;
        };
        let Some(in_game) = &mut self.in_game else {
            return Wake::Never;
        };
        let (swap, wake) = in_game.step(&commit, moment, clock);
        if let Some(commit) = swap {
            self.queue(commit, "game in progress");
            return Wake::Never;
        }
        wake
    }

    /// Tells the client when an update starts or stops being on its way: the updater is
    /// downloading a newer version, or has one ready that the watch has yet to ask the host to
    /// swap to. This runs before the frame's swap request, so the notice stays up until the host
    /// swaps. A host that cannot load the version marks it bad and keeps this library running,
    /// and the next frame takes the notice away.
    fn tell_updating(&mut self) {
        let told = if self.source.fetching() || self.newer().is_some() {
            Told::Updating
        } else {
            Told::Idle
        };
        if told != self.told {
            self.told = told;
            self.inputs.push(Input::Updating(told == Told::Updating));
        }
    }

    /// How many host installs have failed since the last call, for the telemetry's
    /// `host_replace_failed`.
    pub fn take_host_failures(&mut self) -> u32 {
        let failures = self.source.host_failures();
        let new = failures.saturating_sub(self.host_failures);
        self.host_failures = failures;
        u32::try_from(new).unwrap_or(u32::MAX)
    }

    /// What the client is to be told about a version mismatch's check, once.
    pub fn take_inputs(&mut self) -> Vec<Input> {
        std::mem::take(&mut self.inputs)
    }

    /// Follows the check a version mismatch started, on a frame at host clock `clock` (ns). A
    /// newer version that is ready is requested once no table is connected, on the start screen
    /// or in the table's lobby. Until then the watch looks at the updater every
    /// [`MISMATCH_POLL_NS`].
    fn follow_mismatch(&mut self, client: &Client, clock: u64) {
        let ready = self.newer();
        let updating = ready.is_some() || self.source.fetching();
        let polls = self.source.polls();
        let Some(mismatch) = &mut self.mismatch else {
            return;
        };
        let since = *mismatch.since.get_or_insert(clock);
        let finished = polls > mismatch.polls;
        if updating && !mismatch.announced {
            mismatch.announced = true;
            self.inputs.push(Input::UpdateCheck(UpdateCheck::Updating));
        }
        let safe = matches!(client.screen(), Screen::Start | Screen::Lobby)
            && !client.sheet_open()
            && !client.game_in_progress()
            && !client.table_connected();
        if let Some(commit) = ready {
            if safe {
                self.mismatch = None;
                self.queue(commit, "version mismatch");
                self.next_wake = Wake::Never;
                return;
            }
        } else if !updating && (finished || clock >= since.saturating_add(MISMATCH_CHECK_NS)) {
            self.mismatch = None;
            self.inputs.push(Input::UpdateCheck(UpdateCheck::Current));
            self.next_wake = Wake::Never;
            return;
        }
        self.next_wake = Wake::At(clock.saturating_add(MISMATCH_POLL_NS));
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

    /// Checks whether `source` reports a newer commit (`newer`), queueing it if so.
    fn check_ready(&mut self) -> bool {
        let Some(commit) = self.newer() else {
            return false;
        };
        self.queue(commit, "start screen");
        true
    }

    /// Queues the swap to `commit` and logs it with `why`, the moment that allowed it: the first
    /// safe frame on the start screen, or a version mismatch at a manual table. With the
    /// updater's own lines, the log then shows how long a ready version waited for its swap.
    fn queue(&mut self, commit: String, why: &str) {
        vellum_session::journal::info(
            "update",
            "swap requested",
            serde_json::json!({ "from": self.running, "to": commit, "why": why }),
        );
        self.requested = Some(commit.clone());
        self.pending = Some(commit);
    }

    /// The commit `source` reports ready, unless it is the running one, already requested or
    /// marked `bad`.
    fn newer(&mut self) -> Option<String> {
        let commit = self.ready_newer()?;
        (self.requested.as_deref() != Some(commit.as_str())).then_some(commit)
    }

    /// The commit `source` reports ready, unless it is the running one or marked `bad`.
    fn ready_newer(&mut self) -> Option<String> {
        let commit = self.source.ready()?;
        if commit == self.running {
            return None;
        }
        let bad = match &self.checked {
            Some((checked, bad)) if *checked == commit => *bad,
            _ => {
                let bad = self.is_bad(&commit);
                self.checked = Some((commit.clone(), bad));
                bad
            }
        };
        (!bad).then_some(commit)
    }

    /// Whether `commit` is listed in `bad` in `current.json`.
    fn is_bad(&self, commit: &str) -> bool {
        let Some(path) = &self.current_file else {
            return false;
        };
        vellum_update::Current::read(path)
            .ok()
            .flatten()
            .is_some_and(|current| current.is_bad(commit))
    }
}

/// The release number to say the app updated to, when the running version's is `serial` and the
/// host started it with `handoff`. A handoff comes only from another version of the library, when
/// the host swapped to this one or, after a newer one failed, back to it, so the app updated when
/// this version is newer than the one that wrote the handoff ([`HANDOFF_SERIAL`]). A library from
/// before handoffs held a release number wrote none.
#[must_use]
pub fn updated_to(serial: u64, handoff: &serde_json::Value) -> Option<u64> {
    let handed = handoff
        .get(HANDOFF_SERIAL)
        .and_then(serde_json::Value::as_u64);
    (serial > 0 && handoff.is_object() && handed.is_none_or(|handed| serial > handed))
        .then_some(serial)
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
