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
        let wake = client.frame(now, false);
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
