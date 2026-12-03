//! The feeds of a phone's app, which `beryl_client`'s C functions hand the phone's host: one
//! that replays a recording and one that plays a live game.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use beryl_host::{Feed, Inbox};

use super::{AppFeed, Finish, Source, StandIn, game, journal, telemetry};
use crate::audio::Audio;
use crate::bugs::Bugs;
use crate::fixture::Fixture;
use crate::frame_log::Run;
use crate::places::{checkout, now_ms};
use crate::session::{self, Live};

/// The feed of a phone's app (`beryl_client`'s C functions): it replays `fixture`, the recording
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
    let mut bugs = Bugs::new(beryl_session::bugs::dir());
    bugs.attach(inbox);
    surface_app_feed(
        Source::Fixture(Box::new(fixture)),
        Some(name.to_owned()),
        None,
        log_dir,
        display_hz,
        (Finish::AtFixtureEnd, bugs, telemetry::Hooks::off()),
        None,
    )
}

/// The feed of a phone's app that plays a live game: the session thread keeps its replays and
/// its ledger of games in `data_dir`, as the web app keeps them in its data folder on a phone,
/// where the frame log is written too, and sends its views to `inbox`. With `stand_in`, that
/// agent answers the person's decisions in a fresh game. The log names `display_hz`, as
/// `surface_fixture_feed`'s does.
pub(crate) fn surface_live_feed(
    data_dir: PathBuf,
    stand_in: Option<StandIn>,
    display_hz: f32,
    resume: Option<crate::audio::Position>,
    inbox: Inbox,
) -> Box<dyn Feed> {
    let dirs = beryl_shell::Dirs::new(
        &data_dir,
        data_dir.join("logs"),
        beryl_shell::Profile::current(),
    );
    journal::open_player_dirs(&dirs);
    journal::report_write_failures(inbox.clone());
    let mut bugs = Bugs::new(dirs.bugs.clone());
    bugs.attach(inbox.clone());
    let telemetry = telemetry::Hooks::for_surface(dirs.data.clone(), stand_in.is_some());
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
        game::description(agent, opponent, deck, *seed, beryl_host::Class::Default)
    });
    let commands = session::spawn(
        beryl_host::Class::Default,
        {
            let inbox = inbox.clone();
            move || {
                let live = Live::new(Some(dirs), inbox);
                match resolved {
                    Some((agent, deck, opponent, seed)) => live
                        .with_stand_in(&agent, Some(&deck), Some(&opponent), Some(seed))
                        .expect("validated stand-in deck"),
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
        data_dir,
        display_hz,
        (Finish::AtSuspend, bugs, telemetry),
        resume,
    )
}

/// A phone's app feed of `source`, writing its frame log in `log_dir` against `display_hz`,
/// finishing it as `finish` says, writing bug reports with `bugs`, which the host uploads, and
/// holding `telemetry`. Music it plays starts from `resume` when that is the music the previous
/// version of the library was playing.
fn surface_app_feed(
    source: Source,
    fixture: Option<String>,
    game: Option<String>,
    log_dir: PathBuf,
    display_hz: f32,
    (finish, bugs, telemetry): (Finish, Bugs, telemetry::Hooks),
    resume: Option<crate::audio::Position>,
) -> Box<dyn Feed> {
    let (fixture_is_none, game_is_none) = (fixture.is_none(), game.is_none());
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
        // A person's live game plays sound, at the default levels until the settings screen
        // sends others. A replayed recording and an agent's stand-in game stay silent, so that
        // smoke runs make no noise, as `Audio::start_with` does for a desktop run with no window.
        audio: (fixture_is_none && game_is_none).then(|| {
            let audio = Audio::start_with(false, None);
            if let Some(position) = resume {
                audio.resume(position);
            }
            audio
        }),
        saver: None,
        bugs: bugs.uploading(),
        telemetry,
        clock: 0,
        tier: Rc::default(),
        #[cfg(all(feature = "tools", any(unix, windows)))]
        live: None,
    })
}
