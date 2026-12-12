//! The running app (docs/vellum-3d.md, "Hosts", "Threads" and "Driving the running app"): the
//! client on the frame thread, under the desktop host or the windowless one, fed by the
//! session thread or by a replayed recording, writing its frame log.

use kit_ui::input::Input as DeviceInput;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use app_client::Client;
use app_client::Input;
use app_client::command::Request;
use kit_frame::frame::Wake;
use kit_ui::input::{Lifecycle, Size};
use vellum_host::{Feed, Inbox, Opened, Ticked};
#[cfg(feature = "tools")]
use vellum_session::protocol::Side;
use vellum_session::protocol::Status;

use crate::audio::Audio;
use crate::bugs::Bugs;
use crate::fixture::Fixture;
use crate::frame_log::{FrameLog, Run, Summary};
use crate::options::Options;
use crate::session::Commands;
use crate::settings::Saver;

mod failures;
mod feeds;
mod game;
mod installed;
pub mod journal;
mod run;
mod saved;
pub mod swap;
pub mod sweep;
pub use saved::window_of;
pub mod telemetry;
mod timing;

pub(crate) use feeds::{Computer, Place, surface_fixture_feed, surface_live_feed};
pub(crate) use game::StandIn;
pub use installed::record_commit;
pub(crate) use installed::{Installed, platform};
pub use run::run;
#[cfg(feature = "tools")]
pub use run::run_windowless_with_telemetry;

/// The window the app opens, and the windowless host stands in for, in logical points: the
/// size `just client` draws a recording at unless told otherwise.
const SIZE: Size = Size {
    width: 1600.0,
    height: 900.0,
};
/// The rate of the windowless host's ticks: the floor's displays are 60 Hz.
const WINDOWLESS_HZ: f32 = 60.0;
/// The line the app prints when its first frame is shown, which `just client smoke` waits for.
pub const FIRST_SHOWN: &str = "vellum: first frame shown";
/// What the app prints at start, followed by the image origin it will download from: `live`,
/// `nowhere` or a stub server's address.
pub const IMAGES_STARTED: &str = "images: ";
/// The line the app prints when it receives new tuning from `--watch`.
pub const DATA_RELOADED: &str = "vellum: data reloaded";
/// The line the app prints when a replayed recording's last script has ended.
pub const FIXTURE_ENDED: &str = "vellum: fixture ended";
/// The line the app prints when a view first says the game is over.
pub const GAME_OVER: &str = "vellum: game over";
/// The line the app prints, followed by the path, when its live socket is listening.
pub const LIVE_SOCKET: &str = "vellum: live socket";

/// What a finished run left.
pub struct Finished {
    pub summary: Summary,
    pub run: Run,
    pub path: PathBuf,
}

/// Where the client's inputs come from.
enum Source {
    /// The session thread, which takes the client's commands.
    Live(Commands),
    /// A recording, replayed on the frame thread; boxed, being several times the size of
    /// `Live`.
    Fixture(Box<Fixture>),
}

/// What the app adds to the host's frame loop.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about the run"
)]
struct AppFeed {
    source: Option<Source>,
    /// The frame log, made when the host opens and read back after the run.
    log: Rc<RefCell<Option<Logged>>>,
    /// The folder the frame log is written in.
    log_dir: PathBuf,
    /// When the frame log is summarized.
    finish: Finish,
    /// Whether the source has ended: a replayed recording has played to its end, or a view of
    /// the live game has said the game is over.
    ended: bool,
    /// Whether the player asked to quit (`Request::Quit`), which ends the run.
    quit: bool,
    /// The run as known before the host opened; the host fills in the display and adapter.
    run: Run,
    /// Whether the latest view says the AI is searching.
    searching: bool,
    shown_first: bool,
    /// The audio thread, which plays each frame's sounds and the music the client asks for.
    audio: Option<Audio>,
    /// Writes the settings the client asks to save, in a live game.
    saver: Option<Saver>,
    /// The bug report's picture, tree and views, and where reports go.
    bugs: Bugs,
    /// The run's crash reports, analytics and their uploader, in a run a person plays.
    telemetry: telemetry::Hooks,
    /// The game in progress's frame and AI decision times, and the last finished game's
    /// measures for the telemetry's `game_finished` event.
    measures: crate::field::Measures,
    /// The host's clock at the latest frame, in nanoseconds.
    clock: u64,
    /// How the tier was chosen, which the host's setup writes before it opens and `opened`
    /// moves into the frame log.
    tier: crate::tier::Pending,
    /// Watches for safe moments on the start screen to request a library swap, in desktop library
    /// runs whose build has an updater.
    swap: Option<swap::SwapWatch>,
    /// The socket `just client live` speaks to, in a build that has one.
    #[cfg(all(feature = "tools", any(unix, windows)))]
    live: Option<crate::live::Live>,
}

/// When the frame log is finished and its summary written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Finish {
    /// When the run ends: on the desktop.
    AtExit,
    /// When a replayed recording ends: on a phone, whose app never exits by itself.
    AtFixtureEnd,
    /// When the run ends, which is when the game is over: with `--agent`, which plays a whole
    /// game with nobody at the table.
    GameOver,
    /// Never, since a phone's live game never exits by itself: instead its log is summarized
    /// each time the app is suspended and when the game ends, so that a run reading the log
    /// from outside (`just client phone-search`) finds the counts so far.
    AtSuspend,
    /// When the run ends, which is right after the first frame is shown: with
    /// `--exit-at-first-frame`, which the startup instruction count runs under Callgrind.
    AtFirstFrame,
}

/// The frame log, or why there is none.
type Logged = Result<FrameLog, String>;

impl AppFeed {
    /// Connects the feed to the host's inbox: starts the session thread or the replay, and the
    /// live socket in a build that has one.
    fn attach(
        &mut self,
        options: &Options,
        inbox: Inbox,
        window: crate::options::Window,
        settings: Option<&app_client::settings::Settings>,
        dirs: Option<&vellum_shell::Dirs>,
    ) -> Result<(), String> {
        self.bugs.attach(inbox.clone());
        #[cfg(all(feature = "tools", any(unix, windows)))]
        {
            self.live = run::start_live(inbox.clone());
        }
        self.source = Some(run::source(
            options,
            inbox,
            &self.telemetry,
            window,
            settings,
            dirs,
        )?);
        Ok(())
    }

    /// Replays the recording `name` from its start as `seat` sees it, in place of the game or
    /// the recording that fed the client until now: the testing screen's press on a recording.
    /// A recording that cannot be had leaves the source as it was, and says why.
    #[cfg(feature = "tools")]
    fn replay(&mut self, name: &str, seat: Side) {
        match Fixture::new(name, seat) {
            Ok(fixture) => {
                self.source = Some(Source::Fixture(Box::new(fixture)));
                self.ended = false;
            }
            Err(error) => eprintln!("vellum: {error}"),
        }
    }

    /// Gives the client an input from the feed itself, noting what the view says first.
    fn give(&mut self, client: &mut Client, input: Input) {
        self.input(&input);
        client.handle(input);
    }

    /// Every input before the client sees it, with when the operating system stamped it where
    /// the host knows.
    fn seen_input(&mut self, input: &Input, stamped: Option<std::time::Instant>) {
        match input {
            Input::Data(_) => println!("{DATA_RELOADED}"),
            Input::DataError(error) => eprintln!("vellum: data reload failed: {error}"),
            _ => {}
        }
        if let Some(Ok(log)) = self.log.borrow_mut().as_mut() {
            log.input_stamped(input, stamped);
        }
        self.bugs.seen(input);
        if matches!(input, Input::BugSaved(Ok(()))) {
            self.telemetry.queue_reports(self.bugs.folder());
        }
        self.telemetry.input(input);
        self.measures.input(input);
        if let Some(swap) = &mut self.swap {
            swap.input(input);
        }
        if matches!(input, Input::GameStarted { .. })
            && matches!(self.source, Some(Source::Live(_)))
        {
            self.ended = false;
        }
        let mut summarize = false;
        if let Input::Update(update) = input {
            self.searching = matches!(update.view.status, Status::Thinking);
            // A replayed recording ends when its last script has played, not at its game's end.
            let live = matches!(self.source, Some(Source::Live(_)));
            if live
                && !self.ended
                && let Status::Over { outcome } = &update.view.status
            {
                self.ended = true;
                summarize = self.finish == Finish::AtSuspend;
                if let Some(Ok(log)) = self.log.borrow_mut().as_mut() {
                    log.result(
                        game::outcome_text(outcome),
                        u32::from(update.view.turn.number),
                    );
                }
                timing::game_over(&mut self.measures);
                self.telemetry.game_over(
                    update.session,
                    outcome,
                    u32::from(update.view.turn.number),
                    self.measures.finished(),
                    vellum_assets::take_failed_images(),
                );
                println!("{GAME_OVER}");
            }
        }
        if let Input::Device(DeviceInput::Lifecycle(Lifecycle::Suspended)) = input {
            summarize = self.finish == Finish::AtSuspend;
            self.telemetry.flush();
        }
        if summarize && let Some(Ok(log)) = self.log.borrow_mut().as_mut() {
            log.summarize();
        }
    }
}

impl Drop for AppFeed {
    /// A phone's app, which nothing else holds the log of, finishes its log when it ends, and
    /// waits until it is written. The desktop's `run` holds the log too, and finishes it itself.
    fn drop(&mut self) {
        if Rc::strong_count(&self.log) > 1 {
            return;
        }
        if let Some(Ok(log)) = self.log.borrow_mut().take()
            && let Err(error) = log.finish()
        {
            eprintln!("vellum: the frame log could not be written: {error}");
        }
    }
}

impl Feed for AppFeed {
    fn handoff(&mut self, handoff: &mut serde_json::Map<String, serde_json::Value>) {
        if let Some(swap) = &self.swap {
            swap.handoff(handoff);
        }
        if let Some(position) = self.audio.as_ref().and_then(Audio::position) {
            crate::audio::handoff::write(position, handoff);
        }
    }

    fn timing_started(&mut self, epoch: std::time::Instant) {
        timing::start(self, epoch);
    }

    fn timing(&mut self, event: &vellum_host::timing::Timing) {
        timing::record(self, event);
    }

    fn opened(&mut self, opened: &Opened) {
        self.run.display_hz = opened.display_hz;
        self.run.adapter.clone_from(&opened.adapter);
        let log = FrameLog::create(&self.log_dir, &self.run)
            .map_err(|error| format!("the frame log could not be written: {error}"));
        let tiered = self.tier.borrow_mut().take();
        self.telemetry.opened(
            opened,
            tiered.as_ref(),
            log.as_ref().ok().map(FrameLog::path),
        );
        if let (Ok(log), Some(tiered)) = (&log, tiered) {
            log.tier(tiered);
        }
        *self.log.borrow_mut() = Some(log);
    }

    fn input(&mut self, input: &Input) {
        self.seen_input(input, None);
    }

    fn failed(&mut self, error: &vellum_protocol::SessionError) {
        failures::refused(error);
    }

    fn stamped_input(&mut self, input: &Input, stamped: std::time::Instant) {
        self.seen_input(input, Some(stamped));
    }

    fn before(&mut self, client: &mut Client, clock: u64) {
        self.clock = clock;
        self.telemetry.tell(client);
        if let Some(Source::Fixture(fixture)) = &mut self.source {
            if let Some(cards) = fixture.cards() {
                client.handle(Input::Cards(Box::new(cards)));
            }
            for update in fixture.due(clock) {
                self.give(client, Input::Update(Box::new(update)));
            }
        }
    }

    fn after(&mut self, client: &mut Client, ticked: &Ticked) {
        self.telemetry.frame(client.tier(), ticked);
        self.telemetry
            .set_overlay(telemetry::overlay_shown(client.last_frame()));
        self.measures.frame(ticked);
        self.bugs.after(client);
        if let Some(swap) = &mut self.swap {
            swap.after(client, ticked.clock);
            self.telemetry
                .host_replace_failed(swap.take_host_failures());
        }
        let told = self.swap.as_mut().map(swap::SwapWatch::take_inputs);
        for input in told.into_iter().flatten() {
            self.give(client, input);
        }
        for sound in client.sounds() {
            if let Some(audio) = &self.audio {
                audio.play(*sound);
            }
            if let Some(Ok(log)) = self.log.borrow_mut().as_mut() {
                log.sound(sound.id);
            }
        }
        #[cfg(all(feature = "tools", any(unix, windows)))]
        if let Some(live) = &mut self.live {
            live.trees(client, ticked.clock);
        }
        while let Some(command) = client.next_command() {
            match &mut self.source {
                Some(Source::Live(commands)) => {
                    self.telemetry.command(&command);
                    commands.send(command);
                }
                Some(Source::Fixture(fixture)) => match fixture.answer(&command) {
                    Ok((reply, views)) => {
                        client.handle(Input::Reply(reply));
                        for update in views {
                            self.give(client, Input::Update(Box::new(update)));
                        }
                    }
                    Err(error) => eprintln!("vellum: {error}"),
                },
                None => {}
            }
        }
        if ticked.assets_idle
            && let Some(Source::Live(commands)) = &mut self.source
        {
            commands.start_screen_ready();
        }
        let mut summarize = false;
        if let Some(Source::Fixture(fixture)) = &mut self.source {
            fixture.settled(client);
            if !self.ended && fixture.ended(client) {
                self.ended = true;
                fixture.finished_at(ticked.clock);
                println!("{FIXTURE_ENDED} at {:.1} ms", ticked.clock as f64 / 1e6);
            }
            let due = fixture.summary_due(ticked.clock, client.missing_glyphs());
            summarize = due && self.finish == Finish::AtFixtureEnd;
        }
        let mut log = self.log.borrow_mut();
        let Some(Ok(log)) = log.as_mut() else {
            return;
        };
        while let Some(verb) = client.next_unbuilt() {
            log.unbuilt(verb.name());
        }
        log.unplaced(client.unplaced());
        log.assets(
            client.last_frame().faceless_cards(),
            client.missing_glyphs(),
        );
        timing::legacy_frame(log, client, ticked, self.searching);
        if summarize {
            log.summarize();
        }
        if !self.shown_first && ticked.shown.is_some() {
            self.shown_first = true;
            timing::first_frame(&mut self.measures);
            // One short line, once, which `just client smoke` waits for.
            println!("{FIRST_SHOWN} at {:.1} ms", ticked.tick as f64 / 1e6);
        }
    }

    fn platform_request(&mut self) -> Option<Request> {
        if self.quit {
            return None;
        }
        self.swap.as_mut().and_then(swap::SwapWatch::take_request)
    }

    fn request(&mut self, request: &Request) {
        self.telemetry.request(request);
        match request {
            Request::Music(music) => {
                if let Some(audio) = &self.audio {
                    audio.music(*music);
                }
            }
            Request::Audio {
                master,
                music,
                effects,
                muted,
            } => {
                if let Some(audio) = &self.audio {
                    audio.levels(*master, *music, *effects, *muted);
                }
            }
            Request::Quit => {
                self.quit = true;
                if let Some(swap) = &mut self.swap {
                    swap.request(request);
                }
            }
            Request::SaveSettings(settings) => {
                if let Some(saver) = &self.saver {
                    saver.save(settings.clone());
                }
            }
            #[cfg(feature = "tools")]
            Request::Replay { name, seat } => self.replay(name, *seat),
            Request::FreezeFrame => {
                let replayed = match &self.source {
                    Some(Source::Fixture(fixture)) => Some(fixture.replayed_at(self.clock)),
                    _ => None,
                };
                self.bugs.freeze(replayed);
                timing::freeze(self);
            }
            Request::SaveBug { .. } => timing::save(self, request),
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            Request::ExportBugs => self.bugs.export(),
            _ => {}
        }
    }

    fn wake(&self) -> Wake {
        #[cfg(all(feature = "tools", any(unix, windows)))]
        if self.live.as_ref().is_some_and(crate::live::Live::has_work) {
            return Wake::Now;
        }
        let fixture = match &self.source {
            Some(Source::Fixture(fixture)) => fixture.wake(),
            _ => Wake::Never,
        };
        let swap = self
            .swap
            .as_ref()
            .map_or(Wake::Never, swap::SwapWatch::wake);
        earlier(fixture, swap)
    }

    fn capture_wanted(&mut self) -> bool {
        #[cfg(all(feature = "tools", any(unix, windows)))]
        let live = (self.live.as_mut()).is_some_and(crate::live::Live::picture_wanted);
        #[cfg(not(all(feature = "tools", any(unix, windows))))]
        let live = false;
        self.bugs.capture_wanted(live)
    }

    fn gpu_fault(&mut self, fault: &vellum_render::GpuFault) {
        failures::gpu_fault(fault);
    }

    fn captured(&mut self, picture: Result<vellum_render::Picture, String>) {
        let picture = self.bugs.captured(picture);
        #[cfg(all(feature = "tools", any(unix, windows)))]
        if let (Some(live), Some(picture)) = (&mut self.live, picture) {
            live.picture(picture);
        }
        #[cfg(not(all(feature = "tools", any(unix, windows))))]
        drop(picture);
    }

    #[cfg(all(feature = "tools", any(unix, windows)))]
    fn scripts(&mut self) -> Vec<(u64, vellum_host::Drive)> {
        self.live
            .as_mut()
            .map(crate::live::Live::scripts)
            .unwrap_or_default()
    }

    #[cfg(all(feature = "tools", any(unix, windows)))]
    fn script_done(&mut self, id: u64, result: Result<(), String>) {
        if let Some(live) = &mut self.live {
            live.script_done(id, result);
        }
    }

    fn exiting(&mut self) {
        timing::exiting(self);
        self.telemetry.exiting();
    }

    fn shutdown_workers(&mut self) {
        if let Some(Source::Live(commands)) = self.source.take() {
            commands.close_and_join();
        }
        sweep::join();
    }

    fn ended(&self) -> bool {
        #[cfg(all(feature = "tools", any(unix, windows)))]
        if self.live.as_ref().is_some_and(crate::live::Live::quit) {
            return true;
        }
        self.quit
            || (self.finish == Finish::GameOver && self.ended)
            || (self.finish == Finish::AtFirstFrame && self.shown_first)
    }
}

/// The sooner of two wakes.
fn earlier(first: Wake, second: Wake) -> Wake {
    match (first, second) {
        (Wake::Now, _) | (_, Wake::Now) => Wake::Now,
        (Wake::At(a), Wake::At(b)) => Wake::At(a.min(b)),
        (Wake::At(at), Wake::Never) | (Wake::Never, Wake::At(at)) => Wake::At(at),
        (Wake::Never, Wake::Never) => Wake::Never,
    }
}
