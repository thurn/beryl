//! Telemetry in the running app: the one `vellum_telemetry::Telemetry` of a run in which a person
//! plays, started before the feed exists so that a crash on the start screen has a spool to go
//! to, and held by the feed. The feed hands it the settings the player saves, which may change
//! the two switches, and gives it a bounded time to send what waits when the app exits or, on a
//! phone, is suspended.
//!
//! Starting telemetry also starts the crash reporter (`vellum_telemetry::crash`) when crash
//! reports have a destination. Its panic hook runs before the journal's, which `main` and, on a
//! phone, `log_errors_in` install earlier, and then calls it. A desktop run also starts the
//! monitor of native crashes (`vellum_telemetry::minidump`), when "Collect crash reports" is on or
//! the Analytics prompt has not been answered: `main` handles the monitor's flag. A yes given
//! during the run takes effect for native crashes at the next start.
//!
//! It also sends the events of the app's start: `app_started` after the first frame shown,
//! `consent_answered` when the Analytics prompt is answered "Yes", `tier_chosen` from the
//! startup measurement, and `tier_changed` when the rate rule or the player changes the tier or
//! the frame rate. Whether the last run ended cleanly is told by a marker file,
//! `<data>/telemetry/running` ([`marker`]): it is made at start and removed when the app exits
//! or a phone's app is suspended, so finding it at start means the run before was ended some
//! other way. The marker is kept only while gameplay logs are on, so that a run with both
//! switches off writes nothing.
//!
//! It sends `error` events too, each kind at most once per run and never with a path or message
//! text: `save_failed` for a failed write of the player's data (the code says what was being
//! written, see [`write_code`]), `resume_failed` and `save_moved_aside` when a saved game could
//! not be restored, `image_failed` when card images failed to download (the assets count them
//! and the feed reads the count at game over, so a bad network sends one event, not one per
//! card), `stall` for a game that ends stalled, and `host_replace_failed` when installing a newer
//! desktop host failed. [`Hooks::errors_seen`] counts every occurrence for `game_finished`.
//! Unattended runs, manual tables and recordings start no telemetry.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, PoisonError, Weak};
use std::time::Instant;

use app_client::command::{Reply, Request, SessionCommand};
use app_client::settings::Settings;
use app_client::{Client, Failure, Input};
use kit_ui::input::{Input as DeviceInput, Lifecycle, PadEvent, PointerKind, Tier};
use vellum_host::rate::Step;
use vellum_host::{Opened, Ticked};
use vellum_session::SessionId;
use vellum_session::protocol::OutcomeView;
use vellum_telemetry::constants::EXIT_FLUSH;
use vellum_telemetry::crash::JOURNAL_ATTACHMENT_RECORDS;
use vellum_telemetry::facts::Facts;
use vellum_telemetry::{
    Clock, Consent, CrashReports, Event, Options as TelemetryOptions, Reporter, SystemClock,
    Telemetry, Urls,
};

use crate::field::GameMeasures;
use crate::options::Options;
use crate::tier::Tiered;

mod errors;
pub(crate) mod host;
mod matches;
mod receipts;
mod timing;
mod update;
pub use errors::{ErrorCounts, Kind, write_code, write_failed};
use errors::{Errors, WRITES, Writes, stall_code};
use matches::{PendingMatch, StartedGame, game_finished_event};
use timing::Timing;
pub use timing::overlay_shown;

/// The environment name crash reports and analytics events carry for a build that was not
/// installed by the updater (a developer build, a phone build, or an explicit library).
const DEVELOPMENT_CHANNEL: &str = "development";

/// The crash handler and its monitor process, which exist only on the desktop: the phones report
/// Rust panics only.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
type Native = vellum_telemetry::minidump::Watch;
#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
type Native = ();

/// When the process started, as near as the app can tell: the first call of
/// [`process_started`].
static PROCESS_STARTED: OnceLock<Instant> = OnceLock::new();

/// When the process started. `main` and the phone library's entry points call it first, so
/// that `app_started` measures the time to the first frame from there.
pub fn process_started() -> Instant {
    *PROCESS_STARTED.get_or_init(Instant::now)
}

/// The marker file whose presence at start says that the last run did not end cleanly.
#[must_use]
pub fn marker(data: &Path) -> PathBuf {
    data.join("telemetry").join("running")
}

/// The run's telemetry and crash reporter, or neither, the consent last applied to it, whether
/// the client has been told that it has a destination, and what the start events need to know.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about the run"
)]
pub struct Hooks {
    telemetry: Option<Arc<Telemetry>>,
    /// Held, never read: panics are reported while it lives.
    _reporter: Option<Reporter>,
    /// The native crash handler, on a desktop run.
    #[cfg_attr(
        all(
            not(any(target_os = "macos", windows, target_os = "linux")),
            not(feature = "tools")
        ),
        expect(
            dead_code,
            reason = "only the desktop crash monitor and `--crash-test` read it"
        )
    )]
    native: Option<Native>,
    consent: Consent,
    told: bool,
    update_seen: Option<update::Seen>,
    /// The receipt counter value the start screen's report list was last given.
    receipts_shown: Option<u64>,
    /// Whether the run before this one ended cleanly, read at start.
    last_run_clean: bool,
    /// Whether `app_started` has been sent.
    started: bool,
    /// The tier as of the last frame, once a frame has been drawn.
    tier: Option<Tier>,
    /// Whether the host has said memory is low, after which the tier stays Baseline.
    low_memory: bool,
    /// The display's refresh rate, once the host has opened.
    display_hz: f32,
    errors: Errors,
    game_errors: ErrorCounts,
    writes: Writes,
    pending_start: Option<PendingMatch>,
    games: Vec<StartedGame>,
    timing: Timing,
}

impl Hooks {
    /// No telemetry, for a run nobody plays.
    #[must_use]
    pub fn off() -> Self {
        Self {
            telemetry: None,
            _reporter: None,
            native: None,
            consent: Consent::default(),
            told: false,
            update_seen: None,
            receipts_shown: None,
            last_run_clean: true,
            started: false,
            tier: None,
            low_memory: false,
            display_hz: 0.0,
            errors: Errors::default(),
            game_errors: ErrorCounts::default(),
            writes: Writes::default(),
            pending_start: None,
            games: Vec::new(),
            timing: Timing::new(0, Arc::new(SystemClock::default())),
        }
    }

    /// Starts telemetry over the data folder `data` with the switches in `settings` (both off
    /// when there are none), sending to `urls`, and reports panics into its spool.
    #[must_use]
    pub fn start(data: PathBuf, settings: Option<&Settings>, urls: Urls) -> Self {
        Self::start_on_channel(data, settings, urls, None)
    }

    /// [`Hooks::start`] with the update channel `channel` the host follows, or `development`
    /// when `None`.
    #[must_use]
    pub fn start_on_channel(
        data: PathBuf,
        settings: Option<&Settings>,
        urls: Urls,
        channel: Option<&str>,
    ) -> Self {
        Self::start_with(
            data,
            settings,
            urls,
            Arc::new(SystemClock::default()),
            channel,
        )
    }

    /// [`Hooks::start`] using `clock` for both the uploader and the feed's match and prompt
    /// timers.
    #[must_use]
    pub fn start_with_clock(
        data: PathBuf,
        settings: Option<&Settings>,
        urls: Urls,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self::start_with(data, settings, urls, clock, None)
    }

    fn start_with(
        data: PathBuf,
        settings: Option<&Settings>,
        urls: Urls,
        clock: Arc<dyn Clock>,
        channel: Option<&str>,
    ) -> Self {
        let channel = channel
            .filter(|channel| !channel.is_empty())
            .unwrap_or(DEVELOPMENT_CHANNEL);
        let consent = settings.map(consent).unwrap_or_default();
        let last_run_clean = !marker(&data).exists();
        let scrubber = vellum_shell::Scrubber::for_machine(&data);
        let telemetry = Telemetry::start_with(
            data,
            consent,
            urls,
            TelemetryOptions {
                clock: Arc::clone(&clock),
                ..TelemetryOptions::default()
            },
        );
        let timing = Timing::new(telemetry.match_tenths(), clock);
        let commit = env!("VELLUM_COMMIT");
        let mut facts = Facts::machine();
        host::set_build(&mut facts, commit, channel);
        let reporter = telemetry.report_crashes(CrashReports {
            commit: commit.to_owned(),
            channel: channel.to_owned(),
            facts,
            scrub: Arc::new(move |value| scrubber.scrub_json(value)),
            recent: Arc::new(|| {
                serde_json::to_value(vellum_session::journal::recent_nowait(
                    JOURNAL_ATTACHMENT_RECORDS,
                ))
                .unwrap_or_default()
            }),
        });
        telemetry.update_facts(|facts| {
            host::set_build(facts, commit, channel);
            facts.set_input_kind("mouse");
            if let Some(locale) = settings.and_then(|saved| saved.locale) {
                facts.set_locale(locale.word());
            }
        });
        let update_seen = update::observe(&telemetry, commit, consent);
        let writes = Writes::default();
        *WRITES.lock().unwrap_or_else(PoisonError::into_inner) = Some(writes.clone());
        let hooks = Self {
            writes,
            telemetry: Some(Arc::new(telemetry)),
            _reporter: reporter,
            consent,
            update_seen,
            last_run_clean,
            timing,
            ..Self::off()
        };
        hooks.mark_running(consent.gameplay_logs);
        hooks
    }

    /// The desktop run's telemetry, over the installed app's data folder, where the settings
    /// are read from, for a run in which the viewer plays.
    pub(super) fn for_run(options: &Options, settings: Option<&Settings>) -> Self {
        #[cfg(feature = "tools")]
        if options.fixture.is_some() || options.drive.is_some() {
            return Self::off();
        }
        if options.agent.is_some()
            || options.replay.is_some()
            || options.table.is_some()
            || options.window == Some(crate::options::Window::None)
        {
            return Self::off();
        }
        let Some(dirs) = vellum_shell::Dirs::for_installed_app(vellum_shell::Profile::current())
        else {
            return Self::off();
        };
        let mut hooks = Self::start(dirs.data, settings, urls());
        hooks.watch_native_crashes(&[]);
        hooks
    }

    /// Starts the monitor of native crashes and attaches the crash handler, before the window
    /// is created. A shipped desktop host receives the base and version directories after its
    /// monitor flag and socket, so it can load the same validated version in the child.
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    pub(super) fn watch_native_crashes(&mut self, args: &[&std::ffi::OsStr]) {
        let Some(telemetry) = &self.telemetry else {
            return;
        };
        match std::env::current_exe() {
            Ok(executable) => self.native = telemetry.watch_native_crashes(&executable, args),
            Err(error) => vellum_session::journal::warn(
                "telemetry",
                "the app's executable could not be found, so native crashes are not reported",
                serde_json::json!({ "error": error.to_string() }),
            ),
        }
    }

    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    #[expect(clippy::unused_self, reason = "no monitor of native crashes runs here")]
    pub(super) fn watch_native_crashes(&mut self, _args: &[&std::ffi::OsStr]) {}

    /// Tells the monitor of native crashes what changed: the consent, the install id or the
    /// common properties.
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    fn update_native(&self) {
        if let (Some(native), Some(telemetry)) = (&self.native, &self.telemetry) {
            native.update(telemetry);
        }
    }

    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    #[expect(clippy::unused_self, reason = "no monitor of native crashes runs here")]
    fn update_native(&self) {}

    /// A live surface's telemetry uses the settings it loaded at startup and the update channel
    /// the host follows. A stand-in game, which an agent plays, has none.
    pub(super) fn for_surface(
        data: PathBuf,
        settings: Option<&Settings>,
        stand_in: bool,
        channel: Option<&str>,
    ) -> Self {
        if stand_in {
            return Self::off();
        }
        Self::start_on_channel(data, settings, urls(), channel)
    }

    /// The telemetry, when the run has one.
    #[must_use]
    pub fn telemetry(&self) -> Option<&Telemetry> {
        self.telemetry.as_deref()
    }

    /// A weak reference that lets callers use telemetry while the feed owns it.
    pub fn weak_telemetry(&self) -> Option<Weak<Telemetry>> {
        self.telemetry.as_ref().map(Arc::downgrade)
    }

    /// The handle that uploads finished games' replays, when the run has telemetry.
    #[must_use]
    pub fn replays(&self) -> Option<vellum_telemetry::Replays> {
        self.telemetry().map(Telemetry::replays)
    }

    /// Scans `folder` for completed bug reports without receipts and queues them for the Worker
    /// on the uploader thread, so no frame waits on disk reads or ZIP compression.
    pub fn queue_reports(&self, folder: &Path) {
        if let Some(telemetry) = &self.telemetry {
            let commit = env!("VELLUM_COMMIT");
            let commit = commit.strip_suffix("-dirty").unwrap_or(commit);
            let archiver = vellum_telemetry::bugs::Archiver {
                active: vellum_session::bugs::archive::active,
                write_one: vellum_session::bugs::archive::write_one,
            };
            telemetry.scan_reports(folder.to_path_buf(), commit.to_owned(), archiver);
        }
    }

    /// Whether the run before this one ended cleanly, as `app_started` reports it.
    #[must_use]
    pub fn last_run_clean(&self) -> bool {
        self.last_run_clean
    }

    /// The receipts for the start screen's report list, when a bug report has been answered
    /// finally since they were last handed over, or when an earlier run left any and they have
    /// not been handed over yet.
    pub fn report_receipts(&mut self) -> Option<Input> {
        receipts::due(self.telemetry.as_ref()?, &mut self.receipts_shown)
    }

    /// Tells `client`, once, that this run's telemetry has somewhere to send to, which lets it
    /// ask the Analytics question. A run with no telemetry, or one whose build has no
    /// destinations, says nothing, and the client never asks.
    pub fn tell(&mut self, client: &mut Client) {
        if let Some(input) = self.report_receipts() {
            client.handle(input);
        }
        if self.told {
            return;
        }
        self.told = true;
        if let Some(telemetry) = &self.telemetry {
            telemetry.update_facts(|facts| facts.set_locale(client.locale().word()));
            if telemetry.urls().any_destination() {
                client.handle(Input::Telemetry(true));
            }
        }
    }

    /// A request the client made: settings saved with a switch or the Analytics answer changed
    /// apply the new consent, and an answer of "Yes" sends `consent_answered`.
    pub fn request(&mut self, request: &Request) {
        let (Some(telemetry), Request::SaveSettings(settings)) = (&self.telemetry, request) else {
            return;
        };
        if let Some(locale) = settings.locale {
            telemetry.update_facts(|facts| facts.set_locale(locale.word()));
        }
        let consent = consent(settings);
        if consent != self.consent {
            let answered_yes = !self.consent.asked && consent.asked && consent.gameplay_logs;
            self.consent = consent;
            telemetry.set_consent(consent);
            if consent.asked
                && let Some(seen) = self.update_seen.take()
                && answered_yes
            {
                seen.save(telemetry.data());
            }
            self.mark_running(consent.gameplay_logs);
            if answered_yes {
                telemetry.record(&Event::ConsentAnswered);
            }
            self.update_native();
        }
    }

    /// Notes a command sent to the live session: remembers `Start` requests so `match_started`
    /// can name the built-in deck keys and AI effort once the session starts, and sends
    /// `prompt_answered` when `Choose`, `Click` or `PassOn` answers an open decision.
    pub fn command(&mut self, command: &SessionCommand) {
        let Some(telemetry) = &self.telemetry else {
            return;
        };
        if let SessionCommand::Start(request) = command {
            self.pending_start = Some(PendingMatch::from_request(request));
        }
        self.timing
            .command(command, Some(telemetry), self.consent.gameplay_logs);
    }

    /// Tells the prompt timer whether the bug report sheet or Analytics prompt is open.
    pub fn set_overlay(&mut self, open: bool) {
        if self.telemetry.is_some() {
            self.timing.set_overlay(open);
        }
    }

    /// Notes what an input says about the run: the kind of device the player last used, the
    /// display's size, low memory, a session starting (`match_started`), and a phone's
    /// suspension, after which the system may end the app without a word, so that the run counts
    /// as ended cleanly until it resumes.
    pub fn input(&mut self, input: &Input) {
        self.send_write_failures();
        match input {
            Input::Failure(Failure::SaveNotRestored) => {
                self.note(Kind::ResumeFailed, 1, 1);
                self.note(Kind::SaveMovedAside, 1, 1);
            }
            Input::Reply(Reply::Started(Err(_))) => self.pending_start = None,
            Input::GameStarted {
                session,
                game,
                resumed,
            } => {
                self.remember_game(*session, game.clone());
                if let Some(telemetry) = &self.telemetry {
                    self.timing
                        .game_started(Some(telemetry), self.consent.gameplay_logs);
                    telemetry.set_replay(vellum_session::Sessions::current_replay_nowait());
                    if !*resumed && let Some(pending) = self.pending_start.take() {
                        telemetry.record(&Event::MatchStarted {
                            decks: pending.decks,
                            effort: pending.effort,
                            game: game.clone(),
                        });
                    }
                }
            }
            Input::GameStopped(_) => {
                if let Some(telemetry) = &self.telemetry {
                    telemetry.set_replay(None);
                }
            }
            Input::Update(update) => {
                if let Some(telemetry) = &self.telemetry {
                    self.timing.status(
                        &update.view.status,
                        Some(telemetry),
                        self.consent.gameplay_logs,
                    );
                }
            }
            _ => {}
        }
        let Some(telemetry) = &self.telemetry else {
            return;
        };
        let Input::Device(device) = input else {
            return;
        };
        let kind = match device {
            DeviceInput::Pointer(pointer) => Some(match pointer.kind {
                PointerKind::Touch => "touch",
                PointerKind::Mouse | PointerKind::Pen => "mouse",
            }),
            DeviceInput::Key(_) => Some("keyboard"),
            DeviceInput::Pad(
                PadEvent::Down(_) | PadEvent::Up(_) | PadEvent::Move(_) | PadEvent::Scroll(_),
            ) => Some("controller"),
            _ => None,
        };
        if let Some(kind) = kind {
            self.timing.set_input_kind(kind);
            telemetry.update_facts(|facts| facts.set_input_kind(kind));
        }
        match device {
            DeviceInput::Surface { size, scale, .. } => {
                let (width, height) = (size.width * scale, size.height * scale);
                let hz = self.display_hz;
                telemetry.update_facts(|facts| {
                    facts.set_display(width.round() as u32, height.round() as u32, *scale, hz);
                });
            }
            DeviceInput::Lifecycle(Lifecycle::LowMemory) => self.low_memory = true,
            DeviceInput::Lifecycle(Lifecycle::Suspended) => {
                self.timing
                    .suspended(Some(telemetry), self.consent.gameplay_logs);
                self.mark_running(false);
            }
            DeviceInput::Lifecycle(Lifecycle::Resumed) => {
                self.timing.resumed();
                self.mark_running(self.consent.gameplay_logs);
            }
            _ => {}
        }
    }

    /// The host opened: notes the display's rate, the graphics adapter and the frame log path,
    /// and sends `tier_chosen` when the startup measurement chose the tier.
    pub fn opened(&mut self, opened: &Opened, tiered: Option<&Tiered>, frame_log: Option<&Path>) {
        self.display_hz = opened.display_hz;
        let Some(telemetry) = &self.telemetry else {
            return;
        };
        telemetry.set_frame_log(frame_log.map(Path::to_path_buf));
        telemetry.update_facts(|facts| {
            facts.set_adapter_label(&opened.adapter);
            if let Some(display) = &mut facts.display {
                display.hz = opened.display_hz;
            }
            if let Some(tiered) = tiered {
                facts.set_tier(&tiered.tier);
            }
        });
        if let Some(tiered) = tiered {
            telemetry.record(&Event::TierChosen {
                setting: tiered.setting.clone(),
                median_ms: tiered.median_ms,
                slowest_ms: tiered.slowest_ms,
                tier: tiered.tier.clone(),
            });
        }
        self.update_native();
    }

    /// A frame was drawn in `tier`: sends `app_started` after the first frame shown, and
    /// `tier_changed` when the tier or the rate changed since the frame before.
    pub fn frame(&mut self, tier: Tier, ticked: &Ticked) {
        self.send_write_failures();
        let Some(telemetry) = &self.telemetry else {
            return;
        };
        self.timing
            .tick(Some(telemetry), self.consent.gameplay_logs);
        let was = self.tier.replace(tier);
        if was != Some(tier) {
            telemetry.update_facts(|facts| facts.set_tier(tier_word(tier)));
        }
        if !self.started && ticked.shown.is_some() {
            self.started = true;
            telemetry.record(&timing::app_started(self.last_run_clean));
        }
        if let Some(was) = was
            && was != tier
        {
            let reason = if ticked.step == Some(Step::Baseline) {
                "rate_rule"
            } else if self.low_memory {
                "low_memory"
            } else {
                "setting"
            };
            telemetry.record(&changed(tier_word(was), tier_word(tier), reason));
        }
        if let Some(Step::Rate(hz)) = ticked.step {
            let (from, to) = (
                format!("{}hz", ticked.hz.round()),
                format!("{}hz", hz.round()),
            );
            telemetry.record(&changed(&from, &to, "rate_rule"));
        }
    }

    /// How many times each kind of error happened in this run.
    #[must_use]
    pub fn errors_seen(&self) -> ErrorCounts {
        self.errors.counts
    }

    /// The game ended with `outcome` on `turns` with `measures`, and the asset workers have
    /// counted `images_failed` failed downloads since the last game: sends `image_failed` for a
    /// bad network, `stall` for a stalled game, and `game_finished`.
    pub fn game_over(
        &mut self,
        session: SessionId,
        outcome: &OutcomeView,
        turns: u32,
        measures: Option<&GameMeasures>,
        images_failed: u64,
    ) {
        self.send_write_failures();
        if images_failed > 0 {
            self.note(
                Kind::ImageFailed,
                1,
                u32::try_from(images_failed).unwrap_or(u32::MAX),
            );
        }
        if let OutcomeView::Stalled { reason } = outcome {
            let code = stall_code(*reason);
            self.note(Kind::Stall, code, 1);
            if let Some(telemetry) = &self.telemetry {
                telemetry.report_stall(code);
            }
        }
        let game_errors = std::mem::take(&mut self.game_errors);
        let (game, duration_s) = self.take_game(session);
        let Some(telemetry) = &self.telemetry else {
            return;
        };
        self.timing
            .game_over(Some(telemetry), self.consent.gameplay_logs);
        telemetry.set_replay(None);
        telemetry.record(&game_finished_event(
            outcome,
            turns,
            duration_s,
            measures,
            game_errors,
            game,
        ));
    }

    fn remember_game(&mut self, session: SessionId, game: Option<String>) {
        self.games.push(StartedGame {
            session,
            game,
            started_at: Instant::now(),
        });
        if self.games.len() > 4 {
            self.games.remove(0);
        }
    }

    fn take_game(&mut self, session: SessionId) -> (Option<String>, f64) {
        let Some(pos) = self.games.iter().position(|g| g.session == session) else {
            return (None, 0.0);
        };
        let started = self.games.remove(pos);
        (started.game, started.started_at.elapsed().as_secs_f64())
    }

    /// Sends the events for writes that failed since the last call.
    fn send_write_failures(&mut self) {
        let codes =
            std::mem::take(&mut *self.writes.0.lock().unwrap_or_else(PoisonError::into_inner));
        for code in codes {
            self.note(Kind::SaveFailed, code, 1);
        }
    }

    /// Counts `times` occurrences of `kind` and sends its event if this run has not yet.
    fn note(&mut self, kind: Kind, code: u8, times: u32) {
        let index = kind.index();
        let count = &mut self.errors.counts.0[index];
        *count = count.saturating_add(times);
        let game_count = &mut self.game_errors.0[index];
        *game_count = game_count.saturating_add(times);
        if std::mem::replace(&mut self.errors.sent[index], true) {
            return;
        }
        if let Some(telemetry) = &self.telemetry {
            telemetry.record(&Event::Error {
                kind: kind.name().to_owned(),
                code: code.to_string(),
            });
        }
    }

    /// Gives the uploader [`EXIT_FLUSH`] to send what waits: when the app exits, and when a
    /// phone's app is suspended, since the system may end it without a word after that.
    pub fn flush(&self) {
        if let Some(telemetry) = &self.telemetry {
            telemetry.flush(EXIT_FLUSH);
        }
    }

    /// The app is about to exit: stops counting match time, saves `state.json`, sends what
    /// waits, and removes the marker, since this run ended cleanly.
    pub fn exiting(&mut self) {
        if let Some(telemetry) = &self.telemetry {
            self.timing
                .exiting(Some(telemetry), self.consent.gameplay_logs);
        }
        self.flush();
        self.mark_running(false);
    }

    /// Makes the marker file when `running`, and removes it otherwise.
    fn mark_running(&self, running: bool) {
        let Some(telemetry) = &self.telemetry else {
            return;
        };
        let file = marker(telemetry.data());
        let result = if running {
            file.parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&file, b""))
        } else {
            match std::fs::remove_file(&file) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }
        };
        if let Err(error) = result {
            eprintln!("vellum: the telemetry marker could not be changed: {error}");
        }
    }
}

/// Where a run sends: the build's destinations, except that a tools build takes the Sentry DSN,
/// `PostHog` host and Worker origin from `VELLUM_SENTRY_DSN`, `VELLUM_POSTHOG_HOST` and
/// `VELLUM_WORKER_BASE` when set, so a test can point them at a stub or a closed port.
fn urls() -> Urls {
    #[cfg_attr(
        not(feature = "tools"),
        expect(unused_mut, reason = "tools builds change it")
    )]
    let mut urls = Urls::from_constants();
    #[cfg(feature = "tools")]
    for (name, url) in [
        ("VELLUM_SENTRY_DSN", &mut urls.sentry_dsn),
        ("VELLUM_POSTHOG_HOST", &mut urls.posthog_host),
        ("VELLUM_WORKER_BASE", &mut urls.worker_base),
    ] {
        *url = std::env::var(name).unwrap_or_else(|_| std::mem::take(url));
    }
    urls
}

/// Runs `--crash-test`: starts telemetry as a desktop run does, which starts the monitor of
/// native crashes, then faults as `fault` says, so a test sees a minidump reach the spool.
#[cfg(feature = "tools")]
pub fn crash_test(options: &Options, fault: crate::crash_test::Fault) -> std::process::ExitCode {
    let (settings, _, _) = super::saved::player_settings(options);
    let hooks = Hooks::for_run(options, settings.as_ref());
    if hooks.native.is_none() {
        eprintln!("vellum: --crash-test: the monitor of native crashes did not start");
        return std::process::ExitCode::from(1);
    }
    crate::crash_test::fault(fault)
}

/// The word the frame log and the events use for `tier`.
fn tier_word(tier: Tier) -> &'static str {
    match tier {
        Tier::Baseline => "baseline",
        Tier::Enhanced => "enhanced",
    }
}

fn changed(from: &str, to: &str, reason: &str) -> Event {
    Event::TierChanged {
        from: from.to_owned(),
        to: to.to_owned(),
        reason: reason.to_owned(),
    }
}

/// The consent `settings` give: whether the Analytics prompt was answered, and the two
/// switches.
#[must_use]
pub fn consent(settings: &Settings) -> Consent {
    Consent {
        asked: settings.analytics_answered,
        crash_reports: settings.collect_crash_reports,
        gameplay_logs: settings.collect_gameplay_logs,
    }
}
