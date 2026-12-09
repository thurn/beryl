//! The feeds of the app that `vellum_client`'s C functions hand a phone's or a desktop's host:
//! one that replays a recording and one that plays a live game.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use vellum_host::{Feed, Inbox};

use super::{AppFeed, Finish, Installed, Source, StandIn, game, journal, swap, telemetry};
use crate::audio::Audio;
use crate::bugs::Bugs;
use crate::fixture::Fixture;
use crate::frame_log::Run;
use crate::places::{checkout, now_ms};
use crate::session::{self, Live};
use crate::settings::Saver;

/// The feed of a phone's app (`vellum_client`'s C functions): it replays `fixture`, the recording
/// `name`, writes its frame log in `log_dir`, and summarizes it when the replay ends. The
/// log counts frames against `display_hz`, the display's highest rate, where the host's rate
/// rule starts.
pub(crate) fn surface_fixture_feed(
    name: &str,
    fixture: Fixture,
    log_dir: PathBuf,
    display_hz: f32,
    inbox: Inbox,
) -> Box<dyn Feed> {
    let mut bugs = Bugs::new(vellum_session::bugs::dir());
    bugs.attach(inbox);
    surface_app_feed(
        Source::Fixture(Box::new(fixture)),
        Some(name.to_owned()),
        None,
        log_dir,
        display_hz,
        Parts {
            finish: Finish::AtFixtureEnd,
            bugs,
            telemetry: telemetry::Hooks::off(),
            audio: None,
            saver: None,
            tier: Rc::default(),
            swap: None,
        },
    )
}

/// Where the app that plays a live game runs, and what that changes.
pub(crate) enum Place {
    /// A phone, whose host names its data folder. A game a person plays has the settings saved
    /// there and their writer (`installed`); an agent's stand-in game has neither, so that it
    /// changes nothing the player saved. Its host uploads the bug reports it saves.
    Mobile {
        data_dir: PathBuf,
        installed: Option<Box<Installed>>,
        channel: Option<String>,
    },
    /// A desktop, run as the whole app (`VELLUM_MODE_COMPUTER`).
    Computer(Box<Computer>),
}

impl Place {
    fn into_parts(
        self,
    ) -> (
        vellum_shell::Dirs,
        PathBuf,
        Option<Installed>,
        crate::tier::Pending,
        Option<swap::SwapWatch>,
        Option<String>,
    ) {
        match self {
            Place::Mobile {
                data_dir,
                installed,
                channel,
            } => (
                super::installed::mobile_dirs(&data_dir),
                data_dir,
                installed.map(|installed| *installed),
                Rc::default(),
                None,
                channel,
            ),
            Place::Computer(computer) => {
                let Computer {
                    dirs,
                    log_dir,
                    installed,
                    tier,
                    swap,
                    channel,
                } = *computer;
                (dirs, log_dir, Some(installed), tier, swap, channel)
            }
        }
    }
}

/// The desktop app, as the C functions start it.
pub(crate) struct Computer {
    /// Its folders: the installed app's, or those under the data folder the host named.
    pub(crate) dirs: vellum_shell::Dirs,
    /// Where its frame log is written: the data folder the host named, or else the cache's
    /// frames folder, as the static binary's is.
    pub(crate) log_dir: PathBuf,
    /// Its saved settings, their writer and its bugs folder.
    pub(crate) installed: Installed,
    /// Where the host's setup leaves how it chose the tier, for the frame log.
    pub(crate) tier: crate::tier::Pending,
    /// Watches for safe moments to request a library swap, when the updater is running.
    pub(crate) swap: Option<swap::SwapWatch>,
    /// The update channel the host follows, or `None` when not installed by the updater.
    pub(crate) channel: Option<String>,
}

/// The feed of an app that plays a live game: the session thread keeps its replays and its
/// ledger of games in the data folder of `place`, as the web app keeps them in its data folder,
/// and sends its views to `inbox`. A phone writes its frame log there too. With `stand_in`, that agent answers the person's
/// decisions in a fresh game. The log names `display_hz`, as `surface_fixture_feed`'s does.
pub(crate) fn surface_live_feed(
    place: Place,
    stand_in: Option<StandIn>,
    display_hz: f32,
    resume: Option<crate::audio::Position>,
    monitor_version: Option<(&Path, &Path)>,
    inbox: Inbox,
) -> Box<dyn Feed> {
    let (dirs, log_dir, installed, tier, swap, channel) = place.into_parts();
    journal::open_player_dirs(&dirs);
    journal::report_write_failures(inbox.clone());
    let mut telemetry = telemetry::Hooks::for_surface(
        dirs.data.clone(),
        installed.as_ref().and_then(|app| app.settings.as_ref()),
        stand_in.is_some(),
        channel.as_deref(),
    );
    if let Some((data_dir, version)) = monitor_version {
        telemetry.watch_native_crashes(&[data_dir.as_os_str(), version.as_os_str()]);
    }
    let replays = telemetry.replays();
    let calibrate = installed.is_some() && stand_in.is_none();
    let analytics = telemetry.weak_telemetry();
    let resolved = stand_in.map(|stand_in| {
        let deck = stand_in
            .deck
            .unwrap_or_else(|| crate::options::DECK.to_owned());
        let opponent = stand_in
            .opponent
            .unwrap_or_else(|| crate::options::OPPONENT.to_owned());
        let seed = stand_in.seed.unwrap_or_else(session::clock_seed);
        (stand_in.agent, deck, opponent, seed)
    });
    let game = resolved.as_ref().map(|(agent, deck, opponent, seed)| {
        game::description(agent, opponent, deck, *seed, vellum_host::Class::Default)
    });
    // A person's live game plays sound at the saved levels. An agent's stand-in game stays
    // silent, so that smoke runs make no noise, as `Audio::start_with` does for a desktop run
    // with no window.
    let silent = game.is_some();
    let (mut bugs, saver, settings) = match installed {
        Some(installed) => (installed.bugs, installed.saver, installed.settings),
        None => (Bugs::new(dirs.bugs.clone()), None, None),
    };
    telemetry.queue_reports(bugs.folder());
    bugs.attach(inbox.clone());
    let audio = (!silent).then(|| {
        let audio = Audio::start_with(false, settings.as_ref());
        if let Some(position) = resume {
            audio.resume(position);
        }
        audio
    });
    let parts = Parts {
        finish: Finish::AtSuspend,
        bugs,
        telemetry,
        audio,
        saver,
        tier,
        swap,
    };
    let commands = session::spawn(
        vellum_host::Class::Default,
        {
            let inbox = inbox.clone();
            move || {
                let live = Live::new(Some(dirs.clone()), inbox.clone()).uploading(replays.clone());
                match &resolved {
                    Some((agent, deck, opponent, seed)) => live
                        .with_stand_in(agent, Some(deck), Some(opponent), Some(*seed))
                        .expect("validated stand-in deck"),
                    None if calibrate => live.calibrating(
                        settings.as_ref(),
                        analytics.clone(),
                        Box::new(|| Some(crate::calibration::measure())),
                    ),
                    None => live,
                }
            }
        },
        inbox,
    );
    surface_app_feed(
        Source::Live(commands),
        None,
        game,
        log_dir,
        display_hz,
        parts,
    )
}

/// What differs between the feeds `surface_app_feed` makes.
struct Parts {
    /// When the frame log is summarized.
    finish: Finish,
    /// Where bug reports go.
    bugs: Bugs,
    telemetry: telemetry::Hooks,
    /// The audio thread, in a game a person plays.
    audio: Option<Audio>,
    /// The writer of the settings the client asks to save.
    saver: Option<Saver>,
    /// How the tier was chosen, which the host's setup leaves for the frame log.
    tier: crate::tier::Pending,
    /// Watches for safe moments to request a library swap, when the updater is running.
    swap: Option<swap::SwapWatch>,
}

/// The feed of `source` that the C functions' host holds, writing its frame log in `log_dir`
/// against `display_hz`, with the rest of what it holds in `parts`.
fn surface_app_feed(
    source: Source,
    fixture: Option<String>,
    game: Option<String>,
    log_dir: PathBuf,
    display_hz: f32,
    parts: Parts,
) -> Box<dyn Feed> {
    let Parts {
        finish,
        bugs,
        telemetry,
        audio,
        saver,
        tier,
        swap,
    } = parts;
    Box::new(AppFeed {
        source: Some(source),
        log: Rc::new(RefCell::new(None)),
        log_dir,
        finish,
        ended: false,
        quit: false,
        run: Run {
            checkout: checkout(),
            pid: std::process::id(),
            started_ms: now_ms(),
            window: "phone".to_owned(),
            display_hz,
            adapter: String::new(),
            load: None,
            fixture,
            pause_at_ms: None,
            drive: None,
            load_threads: None,
            slow_gpu_ms: None,
            game,
        },
        searching: false,
        shown_first: false,
        audio,
        saver,
        bugs,
        telemetry,
        measures: crate::field::Measures::default(),
        clock: 0,
        tier,
        swap,
        #[cfg(all(feature = "tools", any(unix, windows)))]
        live: None,
    })
}

#[cfg(test)]
mod telemetry_test;
