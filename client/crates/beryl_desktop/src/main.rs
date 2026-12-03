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
//! and `--fixture <name>` set the client's data folder and recording, and `--offscreen` with
//! `--for <milliseconds>` draws offscreen with no window for that long and exits.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod client;
mod events;
mod ffi;
mod frames;
mod library;
#[cfg(target_os = "macos")]
mod macos;
mod requests;
mod wake;
mod window;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;
use std::process::ExitCode;

use crate::ffi::Api;
use crate::library::{Located, locate, seed};

/// What the command line asked for.
#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    library: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    fixture: Option<String>,
    offscreen: bool,
    for_ms: Option<u64>,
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
    if options.offscreen {
        return offscreen::run(
            api,
            &data_dir,
            located.version_dir.as_deref(),
            options.fixture.as_deref(),
            options.for_ms.unwrap_or(2000),
        );
    }
    window::run(window::Launch {
        api,
        data_dir,
        version_dir: located.version_dir,
        fixture: options.fixture,
    })
}

/// The hidden offscreen mode the check families use: the client draws into an offscreen
/// target with no window, for a set time, and the host then closes it and exits.
mod offscreen {
    use std::path::Path;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    use crate::client::{Client, Start};
    use crate::ffi::Api;
    use crate::frames::{Clock, Plan, plan};
    use crate::requests::{Clipboard, Outcome, carry_out};
    use crate::wake::WakeCell;

    /// The offscreen target's size in pixels, the window's default size at one pixel a point.
    const SIZE: (u32, u32) = (1600, 900);
    /// The rate frames are asked for, which no display paces.
    const HZ: f32 = 60.0;

    pub fn run(
        api: Api,
        data_dir: &Path,
        version_dir: Option<&Path>,
        fixture: Option<&str>,
        for_ms: u64,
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
                version_dir,
                fixture,
                display_hz: HZ,
                wake: cell,
            },
        )?;
        client.offscreen(SIZE.0, SIZE.1)?;
        let clock = Clock::start();
        let end = Instant::now() + Duration::from_millis(for_ms);
        let mut clipboard = Clipboard::default();
        let mut frames = 0_u64;
        let tick = Duration::from_secs_f64(1.0 / f64::from(HZ));
        while Instant::now() < end {
            let now = clock.now();
            let wake = client.frame(now);
            frames += 1;
            while let Some(request) = client.next_request() {
                match carry_out(None, &mut clipboard, request) {
                    Outcome::Done => {}
                    Outcome::Paste(text) => client.paste(&text),
                    Outcome::Quit => return Ok(()),
                }
            }
            if client.failed() {
                return Err("the library failed; its error log says why".into());
            }
            let until = match plan(wake, now, HZ) {
                Plan::Run => Instant::now() + tick,
                Plan::Pause => end,
                Plan::PauseUntil(at) => clock.instant(at),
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
        println!("offscreen: {frames} frames in {for_ms} ms");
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
    }
}
