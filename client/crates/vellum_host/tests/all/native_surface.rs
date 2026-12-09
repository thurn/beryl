//! The phone host's frame rate: which display ticks draw when the rate rule has chosen less
//! than the display's highest rate, and a loop paced as a phone's steps from 120 Hz to 60 Hz
//! when frames keep missing 120 Hz, leaving the rate in its `Platform` for the host to apply.
//! Also the phone host before the platform has passed a surface: it has no renderer yet, so a
//! lifecycle input is ignored and no frame is drawn.

use app_client::Input;
use app_client::{Client, Config};
use glam::Vec2;
use kit_frame::frame::{Frame, Wake};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Button, Lifecycle, Modifiers, Pointer, PointerKind, PointerPhase};
use vellum_host::native_surface::{Platform, due};
use vellum_host::{Chosen, Draw, FrameLoop, NativeSurface, NoFeed, Shown};

/// The interval of a 120 Hz display, in nanoseconds.
const INTERVAL_120: u64 = 8_333_333;

/// Which of `ticks` ticks of a display at `display_hz` draw with the rule at `hz`.
fn drawn(ticks: u64, hz: f32, display_hz: f32) -> Vec<u64> {
    let interval = (1e9 / f64::from(display_hz)).round() as u64;
    let mut last = None;
    let mut drawn = Vec::new();
    for tick in 0..ticks {
        let now = tick * interval;
        if due(last, now, hz, display_hz) {
            last = Some(now);
            drawn.push(tick);
        }
    }
    drawn
}

#[test]
fn a_display_faster_than_the_rate_draws_only_on_the_ticks_the_rate_falls_on() {
    assert_eq!(drawn(7, 60.0, 120.0), [0, 2, 4, 6]);
    assert_eq!(drawn(4, 60.0, 60.0), [0, 1, 2, 3]);
    assert_eq!(drawn(10, 40.0, 120.0), [0, 3, 6, 9]);
    assert!(due(None, 5, 30.0, 120.0), "a first tick always draws");
}

/// Discards every frame after 12 ms of encoding: more than half of a 120 Hz interval, so a
/// late frame after it is a miss that drawing explains (`vellum_host::rate`).
struct Discard;

impl Draw for Discard {
    fn draw(&mut self, _frame: &Frame) -> Option<Shown> {
        Some(Shown {
            encoded: 12_000_000,
            ..Shown::default()
        })
    }
}

fn moved(x: f32) -> Input {
    Input::Device(DeviceInput::Pointer(Pointer {
        id: 0,
        kind: PointerKind::Mouse,
        phase: PointerPhase::Move,
        position: Vec2::new(x, 10.0),
        button: Button::None,
        wheel: Vec2::ZERO,
        modifiers: Modifiers::default(),
    }))
}

#[test]
fn frames_that_keep_missing_120_hz_step_the_display_to_60_hz() {
    let client = Client::new(
        crate::test_data::data(),
        Config {
            elements: 64,
            draws: 64,
            name_bytes: 1024,
        },
    );
    let mut frames = FrameLoop::new(client, Platform::default()).paced(120.0, Chosen::BASELINE);
    assert!((frames.ticks_ref().hz() - 120.0).abs() < 1e-3);
    // Each frame comes three 120 Hz intervals after the last: late at 120 Hz, on time at 60.
    // The rule settles for `settle_frames`, then needs `misses` explained misses.
    let mut now = 0;
    for frame in 0..300 {
        frames.handle(moved(frame as f32));
        frames
            .tick(now, &mut Discard)
            .expect("an input wants a frame");
        now += 3 * INTERVAL_120;
    }
    let hz = frames.ticks_ref().hz();
    assert!((hz - 60.0).abs() < 1e-3, "stayed at {hz} Hz");
}

#[test]
fn low_memory_before_a_surface_is_ignored() {
    let mut host = NativeSurface::new(
        Client::new(crate::test_data::data(), Config::LARGEST),
        60.0,
        None,
        |_| Box::new(NoFeed),
    );
    host.lifecycle(Lifecycle::LowMemory);
    host.surface_lost();
    assert_eq!(host.frame(0), Wake::Never);
}

/// Using the same `CAMetalLayer` entry point as iOS catches a reduced device request or a host
/// that forgets to pass the renderer's capability to the frame loop.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
#[allow(unsafe_code)]
fn native_metal_honors_explicit_graphics_settings() {
    use std::cell::{Cell, RefCell};
    use std::ptr::NonNull;
    use std::rc::Rc;

    use app_client::command::Request;
    use app_client::settings::{Graphics, Setting};
    use app_screens::screens::settings::Message;
    use kit_ui::element::Action;
    use kit_ui::input::{Insets, Tier};
    use objc2::rc::Retained;
    use objc2_quartz_core::CAMetalLayer;
    use vellum_host::Feed;
    use vellum_render::Native;

    #[derive(Clone, Default)]
    struct SettingsFeed {
        requested: Rc<Cell<Option<Graphics>>>,
        seen: Rc<RefCell<Vec<(Graphics, Tier)>>>,
    }

    impl Feed for SettingsFeed {
        fn before(&mut self, client: &mut Client, _: u64) {
            self.seen
                .borrow_mut()
                .push((client.graphics_setting(), client.tier()));
            if let Some(graphics) = self.requested.take() {
                client.dispatch(&Action::new(Message::Change(Setting::Graphics(graphics))));
            }
        }
    }

    let layer = CAMetalLayer::new();
    let native =
        Native::MetalLayer(NonNull::new(Retained::as_ptr(&layer).cast_mut().cast()).unwrap());
    let feed = SettingsFeed::default();
    let mut host = NativeSurface::new(
        Client::new(crate::test_data::data(), Config::LARGEST),
        60.0,
        None,
        |_| Box::new(feed.clone()),
    );
    // SAFETY: the layer outlives the host and stays valid until its surface is dropped.
    unsafe { host.surface(native, 800, 600, 2.0, Insets::default()) }.expect("native Metal");

    for (index, graphics) in [Graphics::Enhanced, Graphics::Baseline]
        .into_iter()
        .enumerate()
    {
        feed.requested.set(Some(graphics));
        let _ = host.frame(index as u64 * INTERVAL_120 * 2);
        let saved = std::iter::from_fn(|| host.next_request()).any(|request| {
            matches!(request, Request::SaveSettings(settings) if settings.graphics == graphics)
        });
        assert!(saved, "expected the client to save {graphics:?}");
    }
    let _ = host.frame(4 * INTERVAL_120);
    assert_eq!(
        *feed.seen.borrow(),
        [
            (Graphics::Automatic, Tier::Baseline),
            (Graphics::Enhanced, Tier::Enhanced),
            (Graphics::Baseline, Tier::Baseline),
        ],
    );
}

/// Asks for a picture of every frame and keeps what the host gives the feed.
#[derive(Clone, Default)]
struct FaultFeed {
    faults: std::rc::Rc<std::cell::RefCell<Vec<vellum_render::GpuFault>>>,
    pictures: std::rc::Rc<std::cell::RefCell<Vec<Result<(), String>>>>,
}

impl vellum_host::Feed for FaultFeed {
    fn capture_wanted(&mut self) -> bool {
        true
    }

    fn captured(&mut self, picture: Result<vellum_render::Picture, String>) {
        self.pictures.borrow_mut().push(picture.map(|_| ()));
    }

    fn gpu_fault(&mut self, fault: &vellum_render::GpuFault) {
        self.faults.borrow_mut().push(fault.clone());
    }
}

/// A phone whose GPU device is lost keeps running without drawing: the feed hears of the fault
/// once, to write it to the journal, and a picture asked for after it (a bug report's) is an
/// error the report is saved without, rather than a panic.
#[test]
fn a_lost_device_is_told_to_the_feed_once_and_pictures_fail() {
    let feed = FaultFeed::default();
    let mut host = NativeSurface::new(
        Client::new(crate::test_data::data(), Config::LARGEST),
        60.0,
        None,
        {
            let feed = feed.clone();
            move |_| Box::new(feed)
        },
    )
    .with_setup(|renderer, _| {
        renderer.lose_device();
        Chosen::BASELINE
    });
    host.offscreen(64, 64).expect("a GPU adapter and device");
    for tick in 0..3 {
        host.send(moved(tick as f32));
        let _ = host.frame(tick * INTERVAL_120 * 2);
    }
    let faults = feed.faults.borrow();
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert_eq!(faults[0].kind, vellum_render::FaultKind::Lost);
    let pictures = feed.pictures.borrow();
    assert!(
        !pictures.is_empty() && pictures.iter().all(Result::is_err),
        "{pictures:?}"
    );
}

#[cfg(debug_assertions)]
fn drain_reloads(host: &mut NativeSurface) -> usize {
    use app_client::command::Request;
    std::iter::from_fn(|| host.next_request())
        .filter(|request| matches!(request, Request::Reload))
        .count()
}

/// One lost present asks for no reload and retries on the next frame; two consecutive lost
/// presents issue `Request::Reload` once and stop drawing until the host reloads.
#[cfg(debug_assertions)]
#[test]
fn two_consecutive_lost_presents_request_reload_once() {
    let mut one_loss = NativeSurface::new(
        Client::new(crate::test_data::data(), Config::LARGEST),
        60.0,
        None,
        |_| Box::new(NoFeed),
    )
    .with_setup(|renderer, _| {
        renderer.lose_next_presents(1);
        Chosen::BASELINE
    });
    one_loss
        .offscreen(64, 64)
        .expect("a GPU adapter and device");
    let wake = one_loss.frame(0);
    assert_eq!(wake, Wake::Now, "a single lost present schedules a retry");
    assert_eq!(drain_reloads(&mut one_loss), 0);
    let _ = one_loss.frame(INTERVAL_120 * 2);
    assert_eq!(drain_reloads(&mut one_loss), 0);

    let mut two_losses = NativeSurface::new(
        Client::new(crate::test_data::data(), Config::LARGEST),
        60.0,
        None,
        |_| Box::new(NoFeed),
    )
    .with_setup(|renderer, _| {
        renderer.lose_next_presents(2);
        Chosen::BASELINE
    });
    two_losses
        .offscreen(64, 64)
        .expect("a GPU adapter and device");
    let wake = two_losses.frame(0);
    assert_eq!(wake, Wake::Now);
    assert_eq!(
        drain_reloads(&mut two_losses),
        0,
        "no reload after one loss"
    );

    let wake = two_losses.frame(INTERVAL_120 * 2);
    assert_eq!(wake, Wake::Never, "stops drawing after requesting reload");
    assert_eq!(
        drain_reloads(&mut two_losses),
        1,
        "exactly one reload after two consecutive lost presents"
    );

    two_losses.send(moved(10.0));
    assert_eq!(two_losses.frame(INTERVAL_120 * 4), Wake::Never);
    assert_eq!(drain_reloads(&mut two_losses), 0, "no second reload");
}

#[cfg(all(debug_assertions, target_os = "macos", target_arch = "aarch64"))]
#[test]
#[allow(unsafe_code)]
fn native_metal_two_lost_presents_request_reload_once() {
    use std::ptr::NonNull;

    use kit_ui::input::Insets;
    use objc2::rc::Retained;
    use objc2_quartz_core::CAMetalLayer;
    use vellum_render::Native;

    let layer = CAMetalLayer::new();
    let native =
        Native::MetalLayer(NonNull::new(Retained::as_ptr(&layer).cast_mut().cast()).unwrap());
    let mut host = NativeSurface::new(
        Client::new(crate::test_data::data(), Config::LARGEST),
        60.0,
        None,
        |_| Box::new(NoFeed),
    )
    .with_setup(|renderer, _| {
        renderer.lose_next_presents(2);
        Chosen::BASELINE
    });
    // SAFETY: the layer outlives the host and stays valid until its surface is dropped.
    unsafe { host.surface(native, 64, 64, 1.0, Insets::default()) }.expect("native Metal");
    assert_eq!(host.frame(0), Wake::Now);
    assert_eq!(drain_reloads(&mut host), 0);
    assert_eq!(host.frame(INTERVAL_120 * 2), Wake::Never);
    assert_eq!(drain_reloads(&mut host), 1);
    assert_eq!(host.frame(INTERVAL_120 * 4), Wake::Never);
    assert_eq!(drain_reloads(&mut host), 0);
}
