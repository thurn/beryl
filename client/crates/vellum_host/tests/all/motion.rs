//! The host's reduce-motion reader: converts the system flag to `DeviceInput::ReduceMotion`
//! and sends it to the frame loop at startup when the reader reports one.

use app_client::{Client, Config, Input};
use kit_frame::frame::Frame;
use kit_ui::input::Input as DeviceInput;
use vellum_host::{
    Chosen, Draw, FrameLoop, ReadReduceMotion, Shown, Ticks, reduce_motion_input,
    send_system_motion,
};

struct FakeMotion(Option<bool>);

impl ReadReduceMotion for FakeMotion {
    fn read_reduce_motion(&self) -> Option<bool> {
        self.0
    }
}

#[derive(Default)]
struct NoTicks;

impl Ticks for NoTicks {
    fn set_running(&mut self, _running: bool) {}

    fn set_rate(&mut self, _hz: f32) {}
}

#[derive(Default)]
struct CaptureMotion {
    reduced: Option<bool>,
}

impl Draw for CaptureMotion {
    fn draw(&mut self, frame: &Frame) -> Option<Shown> {
        self.reduced = Some(frame.reduced_motion());
        Some(Shown::default())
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

#[test]
fn reduce_motion_flag_maps_to_device_input() {
    assert_eq!(
        reduce_motion_input(true),
        Input::Device(DeviceInput::ReduceMotion(true))
    );
    assert_eq!(
        reduce_motion_input(false),
        Input::Device(DeviceInput::ReduceMotion(false))
    );
}

#[test]
fn startup_sends_reduce_motion_when_reader_reports_true() {
    let mut frames = FrameLoop::new(client(), NoTicks).paced(60.0, Chosen::BASELINE);
    send_system_motion(&mut frames, &FakeMotion(Some(true)));
    let mut capture = CaptureMotion::default();
    frames.tick(1, &mut capture);
    assert_eq!(capture.reduced, Some(true));
}

#[test]
fn startup_leaves_reduce_motion_off_when_reader_reports_false_or_none() {
    for reported in [Some(false), None] {
        let mut frames = FrameLoop::new(client(), NoTicks).paced(60.0, Chosen::BASELINE);
        send_system_motion(&mut frames, &FakeMotion(reported));
        let mut capture = CaptureMotion::default();
        frames.tick(1, &mut capture);
        assert_eq!(capture.reduced, Some(false), "reported {reported:?}");
    }
}

#[cfg(all(feature = "winit", target_os = "windows"))]
#[test]
fn windows_reads_client_area_animation_preference() {
    let reduced = vellum_host::SystemMotion
        .read_reduce_motion()
        .expect("Windows should return the client-area animation preference");
    // Ignite runs the Windows suite with a Wine prefix that uses the default preference.
    if std::env::var_os("WINEPREFIX").is_some() {
        assert!(!reduced, "Wine enables client-area animations by default");
    }
}
