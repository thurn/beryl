//! Beryl's shipped desktop host: a small program that owns the window and loads the game, the
//! `beryl_client` library, through its C interface (`beryl_client/include/beryl_client.h`).
//! Keeping the game in a library lets the app replace it with a newer version while it runs.
//!
//! The host links no Beryl crate but `beryl_update`, which says where versions are on disk. The
//! developer's static `beryl` binary keeps its own host (`beryl_host`'s winit host), from which
//! this one was ported.
//!
//! A build with the `test-hooks` feature also takes these flags, which no release build has:
//! `--library <path>` loads that library in place of the installed version, `--data-dir <path>`
//! and `--fixture <name>` set the client's data folder and recording, `--offscreen` with
//! `--for <milliseconds>` draws offscreen with no window for that long and exits, and
//! `--swap-to <commit>` with `--after-frames <n>` swaps the offscreen client to the version of
//! that commit in the update folder after its `n`th frame, as if the library had asked.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod client;
mod events;
mod ffi;
mod frames;
mod library;
#[cfg(target_os = "macos")]
mod macos;
mod requests;
mod swap;
mod wake;
mod window;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;
use std::process::ExitCode;

use beryl_update::manifest::parse;

use crate::client::library_commit;
use crate::ffi::Api;
use crate::library::{Located, locate, seed};
use crate::swap::Version;

/// What the command line asked for.
#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    library: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    fixture: Option<String>,
    offscreen: bool,
    for_ms: Option<u64>,
    swap_to: Option<String>,
    after_frames: Option<u64>,
}

/// Reads the command line. A release build takes no flags and ignores any it is given, as the
/// system may pass some of its own (macOS's `-psn_` for a launch from the Finder).
#[cfg(not(feature = "test-hooks"))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the same signature as the test build's"
)]
fn options(arguments: impl IntoIterator<Item = String>) -> Result<Options, String> {
    drop(arguments.into_iter());
    Ok(Options::default())
}

/// Reads the command line, with the test flags.
#[cfg(feature = "test-hooks")]
fn options(arguments: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut arguments = arguments.into_iter();
    while let Some(flag) = arguments.next() {
        let mut value = || {
            arguments
                .next()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match flag.as_str() {
            "--library" => options.library = Some(PathBuf::from(value()?)),
            "--data-dir" => options.data_dir = Some(PathBuf::from(value()?)),
            "--fixture" => options.fixture = Some(value()?),
            "--offscreen" => options.offscreen = true,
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
    }
    Ok(options)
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
    let options = options(std::env::args().skip(1))?;
    let data_dir = match options.data_dir {
        Some(dir) => dir,
        None => beryl_update::installed_base().ok_or("no home folder")?,
    };
    let located = if let Some(library) = options.library {
        Located {
            library,
            version_dir: None,
        }
    } else {
        let exe = std::env::current_exe().map_err(|error| format!("no executable: {error}"))?;
        locate(&data_dir, seed(&exe))
    };
    let api = Api::load(&located.library)?;
    let version = Version {
        commit: commit(&located, &api),
        located,
    };
    if options.offscreen {
        return offscreen::run(
            api,
            &data_dir,
            version,
            options.fixture.as_deref(),
            offscreen::Plan {
                for_ms: options.for_ms.unwrap_or(2000),
                swap_to: options.swap_to,
                after_frames: options.after_frames.unwrap_or(60),
            },
        );
    }
    window::run(window::Launch {
        api,
        data_dir,
        version,
        fixture: options.fixture,
    })
}

/// The commit the version `located` was built from: the one its manifest names, else the one
/// the loaded library reports, as for a library a test build names with `--library`.
fn commit(located: &Located, api: &Api) -> Option<String> {
    located
        .version_dir
        .as_deref()
        .and_then(|dir| std::fs::read(dir.join(beryl_update::paths::MANIFEST)).ok())
        .and_then(|bytes| parse(&bytes).ok())
        .map(|manifest| manifest.sha)
        .or_else(|| library_commit(api))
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
    use crate::requests::{Clipboard, Outcome, carry_out};
    use crate::swap::{Kind, Swapper, Version};
    use crate::wake::WakeCell;

    /// The offscreen target's size in pixels, the window's default size at one pixel a point.
    const SIZE: (u32, u32) = (1600, 900);
    /// The rate frames are asked for, which no display paces.
    const HZ: f32 = 60.0;

    /// How long to run, and the swap to make on the way.
    pub struct Plan {
        pub for_ms: u64,
        /// The commit to swap to after frame `after_frames`.
        pub swap_to: Option<String>,
        pub after_frames: u64,
    }

    pub fn run(
        api: Api,
        data_dir: &Path,
        version: Version,
        fixture: Option<&str>,
        mut run: Plan,
    ) -> Result<(), String> {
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
            },
        )?;
        client.offscreen(SIZE.0, SIZE.1)?;
        let mut swapper = Swapper::new(Layout::new(data_dir), version);
        // A test build checks that a swapped-to library was built from its folder's commit.
        let mut libraries = Libraries {
            data_dir,
            fixture,
            display_hz: HZ,
            wake: cell,
            check_commit: true,
            attach: |client: &mut Client| client.offscreen(SIZE.0, SIZE.1),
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
                _ if swapper.on_trial() => Instant::now() + tick,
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
        let swap = parse(&["--swap-to", "abc123", "--after-frames", "30"]).unwrap();
        assert_eq!(swap.swap_to.as_deref(), Some("abc123"));
        assert_eq!(swap.after_frames, Some(30));
        assert!(parse(&["--after-frames", "many"]).is_err());
    }
}
