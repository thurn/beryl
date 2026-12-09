//! `run`, which runs the desktop app under the winit host or the windowless one, and the
//! helpers that start its source and finish its frame log.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use app_client::settings::Settings;
use app_client::{Client, Config, Input};
use vellum_host::{Inbox, Windowless, WindowlessOptions};
#[cfg(all(
    feature = "winit-host",
    not(any(target_os = "ios", target_os = "android"))
))]
use vellum_host::{WindowMode, WinitHost};
#[cfg(feature = "tools")]
use vellum_session::protocol::Side;
use vellum_shell::Dirs;

#[cfg(all(feature = "tools", any(unix, windows)))]
use super::LIVE_SOCKET;
use super::installed::Installed;
use super::{
    AppFeed, Finish, Finished, IMAGES_STARTED, Logged, SIZE, Source, WINDOWLESS_HZ, game, journal,
    saved, telemetry,
};
#[cfg(feature = "tools")]
use crate::fixture::Fixture;
use crate::options::{Options, Window};
use crate::places::frames_dir;
#[cfg(all(feature = "tools", any(unix, windows)))]
use crate::places::out_dir;
use crate::session::{self, Live};

/// Runs the app as `options` say, until its window closes or `--for` has passed.
///
/// # Errors
///
/// When an option's value names nothing, the host cannot start, or the frame log cannot be
/// written.
pub fn run(options: &Options) -> Result<Finished, String> {
    run_in(options, Installed::for_run(options), None)
}

/// Runs the windowless desktop app with an isolated profile and caller-supplied telemetry.
///
/// # Errors
///
/// When `options` requests a window or the app cannot run.
#[cfg(feature = "tools")]
pub fn run_windowless_with_telemetry(
    options: &Options,
    dirs: &Dirs,
    telemetry: telemetry::Hooks,
) -> Result<Finished, String> {
    if options.window != Some(Window::None) {
        return Err("this run requires --window none".to_owned());
    }
    run_in(options, Installed::in_dirs(dirs), Some((dirs, telemetry)))
}

fn run_in(
    options: &Options,
    mut installed: Installed,
    isolated: Option<(&Dirs, telemetry::Hooks)>,
) -> Result<Finished, String> {
    let pause_at = pause_at(options)?;
    let settings = installed.settings.clone();
    let window = saved::window_of(options, settings.as_ref());
    let run = game::run_of(options, window, pause_at);
    // Started before the host, from the main thread, and stopped when the run ends.
    let _load = options
        .load
        .map(|(threads, class)| crate::load::start(threads, class));
    #[cfg(feature = "tools")]
    let drive = options
        .drive
        .as_deref()
        .map(crate::options::drive_script)
        .transpose()?;
    let slow_gpu = options.slow_gpu.unwrap_or_default();
    let (dirs, telemetry) = isolated.map_or_else(
        || (None, telemetry::Hooks::for_run(options, settings.as_ref())),
        |(dirs, telemetry)| (Some(dirs), telemetry),
    );
    telemetry.queue_reports(installed.bugs.folder());
    let data = crate::data::embedded()?;
    #[cfg(feature = "tools")]
    let (data, reload) = crate::data::initial(data, options.watch);
    let (setup, tier) = crate::tier::setup(settings.as_ref(), options.probe, Arc::clone(&data));
    let audio = installed.audio(window == Window::None);
    let log = Rc::new(RefCell::new(None));
    // Only the winit host draws the screen saver's controls.
    #[cfg(all(
        feature = "winit-host",
        not(any(target_os = "ios", target_os = "android"))
    ))]
    let saver_present = installed.saver.is_some();
    let client = build_client(data, &mut installed)?;
    let Installed { saver, bugs, .. } = installed;
    let mut feed = AppFeed {
        source: None,
        log: Rc::clone(&log),
        log_dir: dirs.map_or_else(frames_dir, |dirs| dirs.logs.clone()),
        finish: if options.exit_at_first_frame {
            Finish::AtFirstFrame
        } else if options.agent.is_some() {
            Finish::GameOver
        } else {
            Finish::AtExit
        },
        ended: false,
        quit: false,
        run: run.clone(),
        searching: false,
        shown_first: false,
        audio: Some(audio),
        saver,
        bugs,
        telemetry,
        measures: crate::field::Measures::default(),
        clock: 0,
        tier,
        swap: None,
        #[cfg(all(feature = "tools", any(unix, windows)))]
        live: None,
    };
    // Tools that start the app read this line to check that a smoke asked for no image host.
    println!("{IMAGES_STARTED}{}", options.images.name());
    let hosted = match window {
        Window::None => {
            let host = Windowless::new(WindowlessOptions {
                size: SIZE,
                scale: f32::from(options.scale),
                hz: WINDOWLESS_HZ,
                pause_at,
                end_after: options.run_for,
                slow_gpu,
            });
            #[cfg(feature = "tools")]
            let host = host.driven(drive).with_images(options.images);
            feed.attach(options, host.inbox(), window, settings.as_ref(), dirs)?;
            #[cfg(feature = "tools")]
            let _watch = crate::data::start_watch(reload, host.inbox())?;
            host.run(client, Box::new(feed), setup)
        }
        // A phone's app is its Swift or Kotlin host, which calls `crate::ffi`.
        #[cfg(any(target_os = "ios", target_os = "android"))]
        _ => Err(
            "a phone has no desktop window: its host calls vellum_client's C functions".to_owned(),
        ),
        // The desktop library, built without the winit host, is given its window by the
        // program that loads it.
        #[cfg(not(any(feature = "winit-host", target_os = "ios", target_os = "android")))]
        _ => Err("this build has no window of its own: run it with --window none".to_owned()),
        #[cfg(all(
            feature = "winit-host",
            not(any(target_os = "ios", target_os = "android"))
        ))]
        _ => {
            let saved = settings.as_ref();
            let host = winit_host(options, window, saver_present, saved, pause_at, slow_gpu)?;
            #[cfg(feature = "tools")]
            let host = host.driven(drive);
            feed.attach(options, host.inbox(), window, settings.as_ref(), dirs)?;
            #[cfg(feature = "tools")]
            let _watch = crate::data::start_watch(reload, host.inbox())?;
            host.run(client, Box::new(feed), setup)
        }
    };
    let log = log.borrow_mut().take();
    finish_run(log, hosted)
}

fn build_client(
    data: Arc<kit_base::data::Data>,
    installed: &mut Installed,
) -> Result<Client, String> {
    let mut client = Client::new(data, Config::LARGEST);
    if let Some(words) = locale_from_env()? {
        client.set_words(words);
    }
    client.set_build_commit(env!("VELLUM_COMMIT"));
    client.handle(Input::Stories(story_sources()));
    installed.hand_over(&mut client);
    #[cfg(feature = "tools")]
    let client = list_recordings(client);
    Ok(client)
}

/// The test locale named by `VELLUM_CLIENT_LOCALE`, if set. Follows `VELLUM_CLIENT_SCANS` so a
/// headless run can override the locale without a CLI flag.
fn locale_from_env() -> Result<Option<vellum_words::Words>, String> {
    let Ok(value) = std::env::var("VELLUM_CLIENT_LOCALE") else {
        return Ok(None);
    };
    let trimmed = value.trim();
    match trimmed {
        "" | "en" | "en-US" => Ok(None),
        #[cfg(feature = "tools")]
        "doubled" => Ok(Some(vellum_words::Words::doubled())),
        other => Err(format!(
            "VELLUM_CLIENT_LOCALE={other:?}: unknown locale; expected en-US{}",
            if cfg!(feature = "tools") {
                " or doubled"
            } else {
                ""
            }
        )),
    }
}

/// The desktop window `options` ask for, opened as `window` says, following the saved Full
/// Screen setting when `follow_saved_mode`, which stops the clock at `pause_at` and adds
/// `slow_gpu` to each frame.
#[cfg(all(
    feature = "winit-host",
    not(any(target_os = "ios", target_os = "android"))
))]
fn winit_host(
    options: &Options,
    window: Window,
    follow_saved_mode: bool,
    settings: Option<&app_client::settings::Settings>,
    pause_at: Option<u64>,
    slow_gpu: std::time::Duration,
) -> Result<WinitHost, String> {
    let mode = match window {
        Window::Background => WindowMode::Background,
        Window::Foreground => WindowMode::Foreground,
        _ => WindowMode::Fullscreen,
    };
    WinitHost::new(vellum_host::Options {
        mode,
        follow_saved_mode,
        title: "Vellum".to_owned(),
        size: (f64::from(SIZE.width), f64::from(SIZE.height)),
        saved_size: settings
            .map_or_else(Default::default, Clone::clone)
            .window_size
            .size(),
        pause_at,
        end_after: options.run_for,
        slow_gpu,
        fixed_hz: options.fixed_hz.map(f32::from),
        images: options.images,
    })
}

/// A tools build lists the recordings, so its start screen offers the testing screen.
#[cfg(feature = "tools")]
fn list_recordings(mut client: Client) -> Client {
    match vellum_inspect::recordings::listed() {
        Ok(names) => client.handle(Input::Recordings(names)),
        Err(error) => eprintln!("vellum: the testing screen has no recordings: {error}"),
    }
    client
}

#[cfg(feature = "tools")]
fn story_sources() -> Arc<[app_client::stories::Source]> {
    vellum_inspect::gallery_sources().unwrap_or_else(|why| {
        eprintln!("vellum: could not load checkout stories: {why}");
        app_client::stories::embedded()
    })
}

#[cfg(not(feature = "tools"))]
use app_client::stories::embedded as story_sources;

/// Finishes the frame log after the host exits, keeping the host's error if it failed. A host
/// that called `Feed::exiting` has written the summary already, and `FrameLog::finish` then
/// writes nothing more.
fn finish_run(log: Option<Logged>, hosted: Result<(), String>) -> Result<Finished, String> {
    if let Err(error) = hosted {
        // The log still gets its summary, so that the frames before the error can be read.
        if let Some(Ok(log)) = log {
            let _ = log.finish();
        }
        return Err(error);
    }
    let log = log.ok_or("the host ended before it opened")??;
    let path = log.path().to_owned();
    let summary = log
        .finish()
        .map_err(|error| format!("the frame log could not be written: {error}"))?;
    let run = crate::frame_log::read_run(&path)?;
    Ok(Finished { summary, run, path })
}

/// The session thread, or with `--fixture` the recording. With `--agent`, the session starts a
/// fresh game that the agent plays for the viewer, and keeps no replay or ledger, so that
/// neither app has an unfinished game of it to resume. With `--replay`, it resumes that file's
/// game and likewise keeps none. Each finished game's replay is uploaded through `replays`, the
/// run's telemetry, which a run nobody plays has none of.
// Only the recording can fail to start, and only a build with `tools` has one.
#[cfg_attr(not(feature = "tools"), expect(clippy::unnecessary_wraps))]
pub(super) fn source(
    options: &Options,
    inbox: Inbox,
    telemetry: &telemetry::Hooks,
    window: Window,
    settings: Option<&Settings>,
    dirs: Option<&Dirs>,
) -> Result<Source, String> {
    #[cfg(feature = "tools")]
    if let Some(name) = &options.fixture {
        return Fixture::new(name, Side::You).map(|fixture| Source::Fixture(Box::new(fixture)));
    }
    #[cfg(not(feature = "tools"))]
    let _ = options;
    let resume = options.replay.clone();
    let resume_table = options.table.clone();
    // A resumed replay or table, like a game an agent plays, keeps no replay or ledger.
    let data = journal::folders_for(options, || dirs.cloned().or_else(saved::data_dirs));
    journal::report_write_failures(inbox.clone());
    let played_by = options.agent.as_ref().map(|agent| {
        (
            agent.clone(),
            options.opponent.clone(),
            options.deck.clone(),
            options.seed,
        )
    });
    let offer = options.offer.clone();
    let calibrate = window != Window::None && data.is_some();
    let settings = settings.cloned();
    let analytics = telemetry.weak_telemetry();
    let replays = telemetry.replays();
    Ok(Source::Live(session::spawn(
        options.search_class,
        {
            let inbox = inbox.clone();
            move || {
                let mut live = Live::new(data.clone(), inbox.clone())
                    .offering(&offer)
                    .uploading(replays.clone());
                if let Some(path) = resume.clone() {
                    live = live.resuming(path);
                }
                if let Some(path) = resume_table.clone() {
                    live = live.resuming_table(path);
                }
                if calibrate {
                    live = live.calibrating(
                        settings.as_ref(),
                        analytics.clone(),
                        Box::new(|| Some(crate::calibration::measure())),
                    );
                }
                match &played_by {
                    Some((agent, opponent, deck, seed)) => live
                        .played_by(agent, opponent, deck, *seed)
                        .expect("validated deck"),
                    None => live,
                }
            }
        },
        inbox,
    )))
}

/// Where `--pause-at` stops the clock, in nanoseconds.
fn pause_at(options: &Options) -> Result<Option<u64>, String> {
    let Some(text) = &options.pause_at else {
        return Ok(None);
    };
    #[cfg(feature = "tools")]
    return crate::fixture::moment(text, options.fixture.as_deref(), SIZE).map(Some);
    #[cfg(not(feature = "tools"))]
    Err(format!("--pause-at {text}: this build cannot pause"))
}

/// Opens the live socket for this process, and says where it is. A socket that cannot be made
/// leaves the app running without one.
#[cfg(all(feature = "tools", any(unix, windows)))]
pub(super) fn start_live(inbox: Inbox) -> Option<crate::live::Live> {
    let pid = std::process::id();
    let dir = crate::live::socket_dir();
    match crate::live::Live::start(&dir, pid, out_dir(), inbox) {
        Ok(live) => {
            println!(
                "{LIVE_SOCKET} {}",
                crate::live::socket_path(&dir, pid).display()
            );
            Some(live)
        }
        Err(error) => {
            eprintln!("vellum: {error}");
            None
        }
    }
}
