//! A renderer whose GPU device is lost, as after a driver reset or an unplugged external GPU.
//! wgpu's default handlers panicked or left a black window; the renderer's own record the fault,
//! refuse every later frame and read-back, and never panic.

use kit_base::atlas::Tier;
use kit_frame::frame::{Frame, FrameBuilder};
use vellum_render::{FaultKind, Limits, Renderer, Target};

#[test]
fn a_lost_device_is_recorded_and_refuses_drawing_and_reading_back() {
    let mut renderer =
        Renderer::headless(Limits::Downlevel, crate::lighting()).expect("a GPU adapter and device");
    let mut frame = Frame::with_capacity(0, 0, 0);
    let frame = FrameBuilder::new(&mut frame, Tier::Baseline, crate::card()).finish();
    let mut target = Target::offscreen(&renderer, 16, 16);
    renderer.render(frame, &mut target);
    assert!(renderer.try_read(&target).is_ok());
    assert_eq!(renderer.fault(), None);

    renderer.lose_device();
    let fault = renderer.fault().expect("the loss is recorded");
    assert_eq!(fault.kind, FaultKind::Lost, "{fault:?}");

    assert_eq!(renderer.render(frame, &mut target).draw_calls, 0);
    assert!(renderer.read_back(&target).is_err());
    assert!(renderer.try_read(&target).is_err());
    renderer.finish();
    assert_eq!(renderer.fault(), Some(fault), "the first fault is kept");
}
