//! Beryl's shipped desktop host: a small program that owns the window and loads the game, the
//! `beryl_client` library, through its C interface (`beryl_client/include/beryl_client.h`).
//! Keeping the game in a library lets the app replace it with a newer version while it runs.
//!
//! Before it loads a version, the host's launch guard (`guard`) chooses it, so that a version
//! that crashes the process is not loaded again. `--channel public` or `--channel canary`
//! puts the install on that release channel.
//!
//! The host links no Beryl crate but `beryl_update`, which says where versions are on disk. The
//! developer's static `beryl` binary keeps its own host (`beryl_host`'s winit host), from which
//! this one was ported.
//!
//! A build with the `test-hooks` feature also takes these flags, which no release build has:
//! `--library <path>` loads that library in place of the installed version, `--public-key <path>`
//! injects a minisign public key file for verifying signed test updates, `--data-dir <path>`
//! and `--fixture <name>` set the client's data folder and recording, `--offscreen` with
//! `--for <milliseconds>` draws offscreen with no window for that long and exits, `--layer`
//! (macOS only) attaches a standalone `CAMetalLayer` instead of an offscreen target, and
//! `--swap-to <commit>` with `--after-frames <n>` swaps the offscreen client to the version of
//! that commit in the update folder after its `n`th frame, as if the library had asked.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod client;
mod events;
mod ffi;
mod frames;
mod guard;
mod library;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod requests;
#[cfg(any(windows, test))]
mod selfinstall;
#[cfg(test)]
#[path = "stub_tests.rs"]
mod stub_tests;
#[cfg(test)]
#[path = "../tests/support.rs"]
mod support;
mod swap;
mod wake;
mod window;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;
use std::process::ExitCode;

use beryl_update::Layout;
#[cfg(feature = "test-hooks")]
use beryl_update::{Keys, PublicKey};

use crate::client::library_commit;
use crate::ffi::Api;
use crate::guard::{Files, Run};
use crate::library::{Source, Validator, seed_anchor, seed_facts};
use crate::swap::Version;

/// What the command line asked for.
#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    #[cfg(feature = "test-hooks")]
    library: Option<PathBuf>,
    #[cfg(feature = "test-hooks")]
    public_key: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    fixture: Option<String>,
    offscreen: bool,
    layer: bool,
    for_ms: Option<u64>,
    swap_to: Option<String>,
    after_frames: Option<u64>,
    /// The release channel to write into `current.json`.
    channel: Option<String>,
}

/// Reads the command line. A release build takes only `--channel public` or
/// `--channel canary`, which puts the install on that release channel, and ignores any other
/// flag, as the system may pass some of its own (macOS's `-psn_` for a launch from the Finder).
/// A test build also takes the test flags, and refuses any other.
fn options(arguments: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut arguments = arguments.into_iter();
    while let Some(flag) = arguments.next() {
        if flag == "--channel" {
            let value = arguments.next().ok_or("--channel needs a value")?;
            if !CHANNELS.contains(&value.as_str()) {
                return Err(format!("--channel takes public or canary, not {value}"));
            }
            options.channel = Some(value);
            continue;
        }
        test_flag(&mut options, &flag, &mut arguments)?;
    }
    Ok(options)
}

/// The release channels an install can follow.
const CHANNELS: [&str; 2] = [beryl_update::PUBLIC_CHANNEL, beryl_update::CANARY_CHANNEL];

/// A release build ignores flags it does not know.
#[cfg(not(feature = "test-hooks"))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the same signature as the test build's"
)]
fn test_flag(_: &mut Options, _: &str, _: &mut impl Iterator<Item = String>) -> Result<(), String> {
    Ok(())
}

/// Reads one of the test flags.
#[cfg(feature = "test-hooks")]
fn test_flag(
    options: &mut Options,
    flag: &str,
    arguments: &mut impl Iterator<Item = String>,
) -> Result<(), String> {
    let mut value = || {
        arguments
            .next()
            .ok_or_else(|| format!("{flag} needs a value"))
    };
    match flag {
        "--library" => options.library = Some(PathBuf::from(value()?)),
        "--public-key" => options.public_key = Some(PathBuf::from(value()?)),
        "--data-dir" => options.data_dir = Some(PathBuf::from(value()?)),
        "--fixture" => options.fixture = Some(value()?),
        "--offscreen" => options.offscreen = true,
        "--layer" => options.layer = true,
        "--for" => {
            let text = value()?;
            let ms = text
                .parse()
                .map_err(|_| format!("--for takes milliseconds, not {text}"))?;
            options.for_ms = Some(ms);
        }
        "--swap-to" => options.swap_to = Some(value()?),
        "--after-frames" => {
            let text = value()?;
            let frames = text
                .parse()
                .map_err(|_| format!("--after-frames takes a number, not {text}"))?;
            options.after_frames = Some(frames);
        }
        _ => return Err(format!("unknown argument {flag}")),
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("beryl: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    #[cfg(windows)]
    if selfinstall::maybe_run()? == selfinstall::Outcome::Exit {
        return Ok(());
    }
    let options = options(std::env::args().skip(1))?;
    let data_dir = match options.data_dir.as_ref() {
        Some(dir) => dir.clone(),
        None => beryl_update::installed_base().ok_or("no home folder")?,
    };
    let validator = make_validator(Layout::new(&data_dir), &options)?;
    // The launch to mark in the launch log once it has run, when the guard chose the version.
    let mut guarded = None;
    let (source, seed) = choose_source(&validator, &options, &mut guarded)?;
    let channel = followed_channel(&Layout::new(&data_dir), &source, options.channel.as_deref());
    let validated = validator.validate(&source)?;
    let api = Api::load(&validated)?;
    let version = Version {
        commit: validated
            .commit()
            .map(str::to_owned)
            .or_else(|| library_commit(&api)),
        located: validated.located(),
        source,
    };
    let result = if options.offscreen {
        offscreen::run(
            api,
            &validator,
            &data_dir,
            version,
            options.fixture.as_deref(),
            offscreen::Plan {
                seed,
                channel,
                for_ms: options.for_ms.unwrap_or(2000),
                layer: options.layer,
                swap_to: options.swap_to,
                after_frames: options.after_frames.unwrap_or(60),
            },
        )
    } else {
        window::run(window::Launch {
            api,
            validator,
            data_dir,
            version,
            seed,
            fixture: options.fixture,
            channel,
        })
    };
    // A short clean quit ends the run of crashes.
    if result.is_ok()
        && let Some((mut files, started_ms)) = guarded
        && let Err(error) = guard::observe(&mut files, started_ms, std::time::Duration::ZERO, true)
    {
        eprintln!("guard: launches.json could not be written: {error}");
    }
    result
}

/// Builds the host's pre-load validator. Shipped builds always use the compiled release keys.
#[cfg(not(feature = "test-hooks"))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the same signature as the test-hooks build's"
)]
fn make_validator(layout: Layout, _options: &Options) -> Result<Validator, String> {
    Ok(Validator::production(layout))
}

/// Builds the host's pre-load validator, allowing `--public-key` in `test-hooks` builds.
#[cfg(feature = "test-hooks")]
fn make_validator(layout: Layout, options: &Options) -> Result<Validator, String> {
    let Some(path) = &options.public_key else {
        return Ok(Validator::production(layout));
    };
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("--public-key {} could not be read: {error}", path.display()))?;
    let key = PublicKey::parse(&text)
        .map_err(|error| format!("--public-key {} is invalid: {error}", path.display()))?;
    Ok(Validator::with_keys(layout, Keys { release: Some(key) }))
}

/// Picks the library source to validate and load at startup.
fn choose_source(
    validator: &Validator,
    options: &Options,
    guarded: &mut Option<(Files, u64)>,
) -> Result<(Source, Option<library::SeedAnchor>), String> {
    #[cfg(feature = "test-hooks")]
    if let Some(library) = &options.library {
        return Ok((Source::Explicit(library.clone()), None));
    }
    let exe = std::env::current_exe().map_err(|error| format!("no executable: {error}"))?;
    let anchor = seed_anchor(&exe);
    let mut files = Files {
        validator: validator.clone(),
    };
    let launch_clock = std::time::Instant::now();
    let chosen = guard::guard(
        &mut files,
        &seed_facts(&anchor),
        options.channel.as_deref(),
        guard::now_ms(),
    );
    for note in &chosen.notes {
        eprintln!("guard: {note}");
    }
    mark_after(files.clone(), chosen.started_ms, launch_clock);
    *guarded = Some((files, chosen.started_ms));
    let source = match chosen.run {
        Run::Version(sha) => Source::Version(sha),
        Run::Seed => Source::Seed(anchor.clone()),
    };
    Ok((source, Some(anchor)))
}

/// The update channel this launch follows, or `None` when the library was loaded explicitly
/// rather than installed by the updater.
#[cfg_attr(
    not(feature = "test-hooks"),
    expect(
        clippy::unnecessary_wraps,
        reason = "test-hooks returns None for an explicit library"
    )
)]
fn followed_channel(layout: &Layout, source: &Source, requested: Option<&str>) -> Option<String> {
    #[cfg(feature = "test-hooks")]
    if matches!(source, Source::Explicit(_)) {
        return None;
    }
    let _ = source;
    let current = beryl_update::Current::read(&layout.current_file())
        .ok()
        .flatten();
    Some(
        requested
            .unwrap_or_else(|| beryl_update::followed_channel(current.as_ref()))
            .to_owned(),
    )
}

/// Marks the launch as having survived once [`guard::CRASH_WINDOW`] has passed,
/// from a thread of its own, so that the window's loop is not involved. If the process dies
/// first, the entry stays unmarked and counts as a crash.
fn mark_after(mut files: Files, started_ms: u64, clock: std::time::Instant) {
    std::thread::spawn(move || {
        std::thread::sleep(guard::CRASH_WINDOW.saturating_sub(clock.elapsed()));
        if let Err(error) = guard::observe(&mut files, started_ms, clock.elapsed(), false) {
            eprintln!("guard: launches.json could not be written: {error}");
        }
    });
}

/// The hidden offscreen mode the check families use: the client draws into an offscreen
/// target with no window, for a set time, and the host then closes it and exits.
mod offscreen {
    use std::path::Path;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    use beryl_update::Layout;

    use crate::client::{Client, Libraries, Start};
    use crate::ffi::Api;
    use crate::frames::{self, Clock, plan};
    use crate::library::Validator;
    use crate::requests::{Clipboard, Outcome, carry_out};
    use crate::swap::{Kind, Swapper, Version};
    use crate::wake::WakeCell;

    /// The offscreen target's size in pixels, the window's default size at one pixel a point.
    const SIZE: (u32, u32) = (1600, 900);
    /// The rate frames are asked for, which no display paces.
    const HZ: f32 = 60.0;

    /// How long to run, and the swap to make on the way.
    pub struct Plan {
        pub seed: Option<crate::library::SeedAnchor>,
        pub channel: Option<String>,
        pub for_ms: u64,
        /// On macOS, attach a standalone `CAMetalLayer` with no window instead of offscreen.
        pub layer: bool,
        /// The commit to swap to after frame `after_frames`.
        pub swap_to: Option<String>,
        pub after_frames: u64,
    }

    /// Either an offscreen target or, on macOS under `test-hooks`, a standalone `CAMetalLayer`.
    enum Target {
        Offscreen,
        #[cfg(all(target_os = "macos", feature = "test-hooks"))]
        Layer(crate::macos::HeadlessLayer),
    }

    impl Target {
        #[cfg_attr(
            all(target_os = "macos", feature = "test-hooks"),
            expect(
                clippy::unnecessary_wraps,
                reason = "non-macOS and release builds return Err for --layer"
            )
        )]
        fn new(layer: bool) -> Result<Target, String> {
            if !layer {
                return Ok(Target::Offscreen);
            }
            #[cfg(all(target_os = "macos", feature = "test-hooks"))]
            {
                Ok(Target::Layer(crate::macos::HeadlessLayer::new(
                    SIZE.0, SIZE.1,
                )))
            }
            #[cfg(not(all(target_os = "macos", feature = "test-hooks")))]
            {
                Err("--layer is only supported on macOS test-hooks builds".into())
            }
        }

        fn attach(&self, client: &mut Client) -> Result<(), String> {
            match self {
                Target::Offscreen => client.offscreen(SIZE.0, SIZE.1),
                #[cfg(all(target_os = "macos", feature = "test-hooks"))]
                Target::Layer(layer) => layer.attach(client, SIZE),
            }
        }
    }

    pub fn run(
        api: Api,
        validator: &Validator,
        data_dir: &Path,
        version: Version,
        fixture: Option<&str>,
        mut run: Plan,
    ) -> Result<(), String> {
        // Declared before `client` so that `client` always drops while any layer is still alive.
        let target = Target::new(run.layer)?;
        let woken = Arc::new((Mutex::new(false), Condvar::new()));
        let cell = WakeCell::leak({
            let woken = Arc::clone(&woken);
            move || {
                let (flag, signal) = &*woken;
                if let Ok(mut flag) = flag.lock() {
                    *flag = true;
                    signal.notify_one();
                }
            }
        });
        let mut client = Client::start(
            api,
            &Start {
                data_dir,
                version_dir: version.located.version_dir.as_deref(),
                fixture,
                display_hz: HZ,
                wake: cell,
                handoff: None,
                channel: run.channel.as_deref(),
            },
        )?;
        target.attach(&mut client)?;
        let mut swapper = Swapper::new(Layout::new(data_dir), version, run.seed);
        // A test build checks that a swapped-to library was built from its folder's commit.
        let mut libraries = Libraries {
            validator,
            data_dir,
            fixture,
            display_hz: HZ,
            wake: cell,
            channel: run.channel.as_deref(),
            check_commit: true,
            attach: |client: &mut Client| target.attach(client),
        };
        let clock = Clock::start();
        let end = Instant::now() + Duration::from_millis(run.for_ms);
        let mut clipboard = Clipboard::default();
        let mut frames = 0_u64;
        let tick = Duration::from_secs_f64(1.0 / f64::from(HZ));
        while Instant::now() < end {
            let now = clock.now();
            let wake = client.frame(now);
            frames += 1;
            swapper.after_frame(&mut libraries, &mut client, now)?;
            let mut asked = None;
            if frames == run.after_frames {
                asked = run.swap_to.take().map(Kind::Swap);
            }
            while asked.is_none()
                && let Some(request) = client.next_request()
            {
                match carry_out(None, &mut clipboard, request) {
                    Outcome::Done => {}
                    Outcome::Paste(text) => client.paste(&text),
                    Outcome::Quit => return Ok(()),
                    Outcome::Swap(commit) => asked = Some(Kind::Swap(commit)),
                    Outcome::Reload => asked = Some(Kind::Reload),
                }
            }
            if let Some(kind) = asked {
                swapper.request(&mut libraries, &mut client, kind, now)?;
            }
            if client.failed() {
                return Err("the library failed; its error log says why".into());
            }
            let until = match plan(wake, now, HZ) {
                _ if swapper.on_trial() || run.swap_to.is_some() => Instant::now() + tick,
                frames::Plan::Run => Instant::now() + tick,
                frames::Plan::Pause => end,
                frames::Plan::PauseUntil(at) => clock.instant(at),
            };
            let (flag, signal) = &*woken;
            let mut signalled = flag.lock().map_err(|_| "the wake lock is poisoned")?;
            let timeout = until.min(end).saturating_duration_since(Instant::now());
            if !*signalled {
                signalled = signal
                    .wait_timeout(signalled, timeout)
                    .map_err(|_| "the wake lock is poisoned")?
                    .0;
            }
            *signalled = false;
        }
        #[cfg(feature = "test-hooks")]
        {
            if let Some(info) = client.build_info() {
                println!("test-hook: build-info {info}");
            }
            if let Some(handoff) = client.handoff() {
                println!("test-hook: handoff {}", String::from_utf8_lossy(&handoff));
            }
        }
        drop(client);
        println!("offscreen: {frames} frames in {} ms", run.for_ms);
        Ok(())
    }
}

#[cfg(all(test, feature = "test-hooks"))]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Options, String> {
        options(arguments.iter().map(|&text| text.to_owned()))
    }

    #[test]
    fn the_test_flags_are_read() {
        let options = parse(&["--library", "/l.dylib", "--offscreen", "--for", "2000"]).unwrap();
        assert_eq!(options.library, Some(PathBuf::from("/l.dylib")));
        assert!(options.offscreen);
        assert_eq!(options.for_ms, Some(2000));
        assert!(parse(&["--for", "soon"]).is_err());
        assert!(parse(&["--library"]).is_err());
        assert!(parse(&["--swap"]).is_err());
        let swap = parse(&["--swap-to", "abc123", "--after-frames", "30", "--layer"]).unwrap();
        assert_eq!(swap.swap_to.as_deref(), Some("abc123"));
        assert_eq!(swap.after_frames, Some(30));
        assert!(swap.layer);
        assert!(parse(&["--after-frames", "many"]).is_err());
        let channel = parse(&["--channel", "canary", "--offscreen"]).unwrap();
        assert_eq!(channel.channel.as_deref(), Some("canary"));
        assert!(parse(&["--channel", "beta"]).is_err());
        let key = parse(&["--public-key", "/tmp/pub.key", "--offscreen"]).unwrap();
        assert_eq!(key.public_key, Some(PathBuf::from("/tmp/pub.key")));
        assert!(parse(&["--public-key"]).is_err());
    }

    #[test]
    fn followed_channel_reads_current_json_and_returns_none_for_explicit_library() {
        let scratch = support::Scratch::new("followed-channel");
        let layout = Layout::new(scratch.path());
        let seed = Source::Seed(crate::library::SeedAnchor {
            library_dir: scratch.path().to_path_buf(),
            version_dir: scratch.path().to_path_buf(),
        });
        assert_eq!(
            followed_channel(&layout, &seed, None).as_deref(),
            Some("public")
        );
        let canary = beryl_update::Current::new("abc".into(), 1, "canary".into());
        std::fs::create_dir_all(layout.root()).unwrap();
        canary.write(&layout.current_file()).unwrap();
        assert_eq!(
            followed_channel(&layout, &seed, None).as_deref(),
            Some("canary")
        );
        assert_eq!(
            followed_channel(&layout, &Source::Explicit(PathBuf::from("/l.dylib")), None),
            None
        );
    }
}
