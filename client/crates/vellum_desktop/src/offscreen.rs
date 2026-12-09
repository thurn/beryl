//! The hidden offscreen mode the check families use: the client draws into an offscreen
//! target with no window, for a set time, and the host then closes it and exits.

use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use vellum_update::Layout;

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
    /// The handoff the first client starts with, so that its start screen's form holds values
    /// that differ from every default (`test-hooks` builds only).
    #[cfg(feature = "test-hooks")]
    pub first_handoff: Option<String>,
    /// The commits to swap to in turn, each asked for when the previous swap has finished.
    #[cfg(feature = "test-hooks")]
    pub swap_chain: Vec<String>,
    /// Print resident bytes after the first and the last swap of `swap_chain`.
    #[cfg(feature = "test-hooks")]
    pub measure_memory: bool,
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

/// A wake callback for the client that sets the flag in `woken` and signals the host loop.
fn wake_cell(woken: &Arc<(Mutex<bool>, Condvar)>) -> &'static WakeCell {
    let woken = Arc::clone(woken);
    WakeCell::leak(move || {
        let (flag, signal) = &*woken;
        if let Ok(mut flag) = flag.lock() {
            *flag = true;
            signal.notify_one();
        }
    })
}

pub fn run(
    api: &Api,
    validator: &Validator,
    data_dir: &Path,
    version: Version,
    fixture: Option<&str>,
    mut run: Plan,
) -> Result<(), String> {
    // Declared before `client` so that `client` always drops while any layer is still alive.
    let target = Target::new(run.layer)?;
    let woken = Arc::new((Mutex::new(false), Condvar::new()));
    let cell = wake_cell(&woken);
    let mut client = Client::start(
        api,
        &Start {
            data_dir,
            version_dir: version.located.version_dir.as_deref(),
            fixture,
            display_hz: HZ,
            wake: cell,
            handoff: first_handoff(&run),
            channel: run.channel.as_deref(),
        },
    )?;
    target.attach(&mut client)?;
    let mut swapper = Swapper::new(Layout::new(data_dir), version, run.seed);
    let mut libraries = Libraries {
        validator,
        data_dir,
        fixture,
        display_hz: HZ,
        wake: cell,
        channel: run.channel.as_deref(),
        attach: |client: &mut Client| target.attach(client),
    };
    let clock = Clock::start();
    let end = Instant::now() + Duration::from_millis(run.for_ms);
    let mut clipboard = Clipboard::default();
    let mut frames = 0_u64;
    let tick = Duration::from_secs_f64(1.0 / f64::from(HZ));
    // `--for` bounds how long the host idles, not the swap: on a loaded machine the first
    // library can use the whole budget before frame `--after-frames`, and the run then ended
    // before the second library drew anything. So a swap that is asked for, or whose new version
    // has not drawn its first frame, keeps the run going. A swap that fails ends its trial, and
    // a version that never draws is ended by the caller's timeout.
    let mut waiting = true;
    #[cfg(feature = "test-hooks")]
    let mut chain =
        crate::chain::Chain::new(std::mem::take(&mut run.swap_chain), run.measure_memory);
    while waiting || Instant::now() < end {
        let now = clock.now();
        let (wake, drawn) = client.frame(now, false);
        frames += 1;
        let drawn_at = drawn.then(|| clock.now());
        swapper.after_frame(&mut libraries, &mut client, drawn_at)?;
        let mut asked = None;
        if frames == run.after_frames {
            asked = run.swap_to.take().map(Kind::Swap);
        }
        #[cfg(feature = "test-hooks")]
        if asked.is_none() && frames >= run.after_frames {
            asked = chain.poll(&swapper, &mut client)?;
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
            #[cfg(feature = "test-hooks")]
            if matches!(kind, Kind::Swap(_)) {
                before_swap(&mut client, data_dir);
            }
            swapper.request(&mut libraries, &mut client, kind, now)?;
        }
        if client.failed() {
            return Err("the library failed; its error log says why".into());
        }
        waiting = run.swap_to.is_some() || swapper.awaiting_first_frame();
        #[cfg(feature = "test-hooks")]
        let chaining = chain.busy();
        #[cfg(not(feature = "test-hooks"))]
        let chaining = false;
        waiting |= chaining;
        let until = match plan(wake, now, HZ) {
            _ if swapper.on_trial() || run.swap_to.is_some() || chaining => Instant::now() + tick,
            frames::Plan::Run => Instant::now() + tick,
            frames::Plan::Pause => end,
            frames::Plan::PauseUntil(at) => clock.instant(at),
        };
        sleep_until(&woken, if waiting { until } else { until.min(end) })?;
    }
    #[cfg(feature = "test-hooks")]
    print_final_state(&mut client);
    drop(client);
    println!("offscreen: {frames} frames in {} ms", run.for_ms);
    Ok(())
}

/// Waits until `until` or until the library's wake call arrives, whichever is first.
fn sleep_until(woken: &(Mutex<bool>, Condvar), until: Instant) -> Result<(), String> {
    let (flag, signal) = woken;
    let mut signalled = flag.lock().map_err(|_| "the wake lock is poisoned")?;
    let timeout = until.saturating_duration_since(Instant::now());
    if !*signalled {
        signalled = signal
            .wait_timeout(signalled, timeout)
            .map_err(|_| "the wake lock is poisoned")?
            .0;
    }
    *signalled = false;
    Ok(())
}

/// Prints the build info and handoff of the library that ends the run, for the swap check.
#[cfg(feature = "test-hooks")]
fn print_final_state(client: &mut Client) {
    if let Some(info) = client.build_info() {
        println!("test-hook: build-info {info}");
    }
    if let Some(handoff) = client.handoff() {
        println!("test-hook: handoff {}", String::from_utf8_lossy(&handoff));
    }
}

/// The bytes the first client starts with: the handoff `--start-handoff` gave.
#[cfg(feature = "test-hooks")]
fn first_handoff(run: &Plan) -> Option<&[u8]> {
    run.first_handoff.as_deref().map(str::as_bytes)
}

/// A release build starts the first client from nothing.
#[cfg(not(feature = "test-hooks"))]
fn first_handoff(_: &Plan) -> Option<&[u8]> {
    None
}

/// Prints what the first client holds immediately before the swap is issued: its handoff and
/// the bytes of `settings.json` in hexadecimal (`none` when the file is missing). The check
/// compares these with the replacement's handoff and with the file after the swap.
#[cfg(feature = "test-hooks")]
fn before_swap(client: &mut Client, data_dir: &Path) {
    use std::fmt::Write as _;

    if let Some(handoff) = client.handoff() {
        println!(
            "test-hook: handoff-before {}",
            String::from_utf8_lossy(&handoff)
        );
    }
    let settings = std::fs::read(data_dir.join("settings.json")).map_or_else(
        |_| "none".to_owned(),
        |bytes| {
            bytes.iter().fold(String::new(), |mut hex, byte| {
                let _ = write!(hex, "{byte:02x}");
                hex
            })
        },
    );
    println!("test-hook: settings-before {settings}");
}
