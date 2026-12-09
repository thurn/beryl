//! A window moved to another display: the client's surface takes the new display's scale, and
//! the frame pacing counts against the new display's refresh rate and asks the ticks (on macOS,
//! the display link) for it.

use std::cell::Cell;

use app_client::{Client, Config, Input};
use kit_ui::input::Input as DeviceInput;
use vellum_host::{Chosen, Display, DisplayWatch, FrameLoop, ReadDisplay, Ticks, Translator};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;

/// A display reader that says whatever display the test has moved the window to.
struct FakeDisplay(Cell<Display>);

impl ReadDisplay for FakeDisplay {
    fn read_display(&self) -> Display {
        self.0.get()
    }
}

/// Ticks that record the last rate the loop asked for.
#[derive(Default)]
struct RateTicks {
    rate: Option<f32>,
}

impl Ticks for RateTicks {
    fn set_running(&mut self, _running: bool) {}

    fn set_rate(&mut self, hz: f32) {
        self.rate = Some(hz);
    }
}

fn client() -> Client {
    Client::new(
        crate::test_data::data(),
        Config {
            elements: 64,
            draws: 64,
            name_bytes: 1024,
        },
    )
}

fn scale_of(input: &Input) -> f32 {
    match input {
        Input::Device(DeviceInput::Surface { scale, .. }) => *scale,
        other => panic!("not a surface: {other:?}"),
    }
}

#[test]
fn a_move_to_another_display_follows_its_scale_and_rate() {
    let opened = Display {
        hz: 120.0,
        scale: 2.0,
    };
    let reader = FakeDisplay(Cell::new(opened));
    let mut watch = DisplayWatch::new(opened);
    let mut translator = Translator::new(PhysicalSize::new(2880, 1800), opened.scale);
    let mut frames =
        FrameLoop::new(client(), RateTicks::default()).paced(opened.hz, Chosen::BASELINE);
    assert_eq!(frames.display_hz(), Some(120.0));

    for (hz, scale) in [(144.0, 1.0), (60.0, 2.0)] {
        reader.0.set(Display { hz, scale });
        watch.follow(
            &WindowEvent::Moved(PhysicalPosition::new(3000, 0)),
            &reader,
            &mut frames,
        );
        // winit's `ScaleFactorChanged` cannot be built outside winit, so the test calls what
        // the translator does with it.
        assert!((scale_of(&translator.scale_changed(scale)) - scale as f32).abs() < 1e-6);
        assert_eq!(frames.display_hz(), Some(hz));
        assert!((frames.hz() - hz).abs() < 1e-4, "{}", frames.hz());
        assert_eq!(frames.ticks_ref().rate, Some(hz));
    }
}

#[test]
fn an_event_that_cannot_change_the_display_reads_nothing_new() {
    let opened = Display {
        hz: 120.0,
        scale: 2.0,
    };
    let reader = FakeDisplay(Cell::new(Display {
        hz: 60.0,
        scale: 2.0,
    }));
    let mut watch = DisplayWatch::new(opened);
    let mut frames =
        FrameLoop::new(client(), RateTicks::default()).paced(opened.hz, Chosen::BASELINE);
    let resized = WindowEvent::Resized(PhysicalSize::new(2000, 1000));
    watch.follow(&resized, &reader, &mut frames);
    assert_eq!(frames.display_hz(), Some(120.0));
    assert_eq!(watch.display(), opened);
}
