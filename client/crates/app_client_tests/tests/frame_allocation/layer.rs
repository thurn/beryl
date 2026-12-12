//! Flat-layer cases for the frame allocation counter.

use std::sync::atomic::Ordering;

use app_client::driver::{Duration, Page, Recording};
use game_table::table::Table;
use glam::Vec2;
use kit_frame::frame::{Frame, FrameBuilder};
use kit_ui::element::{floats, text};
use kit_ui::input::{Input, KeyCode, Nav, PadButton, PadEvent, Size, Tier};
use kit_ui::layout::{FloatLook, Layer};
use vellum_protocol::ipc::{FixtureMessage, LIST_AGENTS};
use vellum_protocol::protocol::Side;

use super::{ALLOCATIONS, card};

/// A float moved and faded by a new look, then written into a frame.
pub(super) fn a_moved_float_allocates_nothing() {
    let mut layer = Layer::new();
    layer.float(floats::LIFE[0], Some(text("20")));
    let mut frame = Frame::with_capacity(64, 256, 1024);
    let table = Table::new(
        crate::test_data::data(),
        game_table::table::Window::default(),
    );
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    layer.set_float_look(
        floats::LIFE[0],
        FloatLook {
            point: Vec2::new(100.0, 50.0),
            anchor: Vec2::new(0.5, 0.5),
            opacity: 0.5,
            tint: Some([255, 0, 0, 255]),
            ..FloatLook::default()
        },
    );
    let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, card());
    layer.write(&mut builder, &table.camera().screen_plane(), false);
    let elements = builder.finish().resolved.len();
    let after = ALLOCATIONS.load(Ordering::Relaxed);
    assert_eq!(elements, 1, "the frame holds the float");
    assert_eq!(
        after - before,
        0,
        "allocations setting a float's look and writing it"
    );
}

/// Measure the paint after input and layout. Animating an idle, pressed
/// or scrolled menu must not allocate, including while a list covers it.
pub(super) fn menu_frames_allocate_nothing() {
    for tier in [Tier::Baseline, Tier::Enhanced] {
        let messages = vec![FixtureMessage::response(
            LIST_AGENTS,
            &Vec::<vellum_protocol::AgentView>::new(),
        )];
        let mut page = Page::new(
            crate::test_data::data(),
            Recording(messages).into(),
            Side::YOU,
            Size {
                width: 1600.0,
                height: 900.0,
            },
        )
        .expect("a menu before the first game");
        page.give_input(app_client::Input::Device(Input::Tier(tier)));
        page.still();
        measure(&mut page, "Home");
        // Interrupt the downward spring before it settles, then open Settings.
        page.nav(Nav::Down);
        page.nav(Nav::Down);
        page.pad(PadEvent::Down(PadButton::South));
        page.step(Duration::from_millis(16));
        measure(&mut page, "press");
        page.pad(PadEvent::Up(PadButton::South));
        page.step(Duration::from_millis(96));
        measure(&mut page, "release");
        page.still();
        page.find("toggle \"Auto Tap\"");
        measure(&mut page, "Settings");
        page.key(KeyCode::Tab);
        for _ in 0..3 {
            page.nav(Nav::Down);
        }
        page.still();
        page.nav(Nav::Confirm);
        page.still();
        page.find("menuitem \"85%\"");
        measure(&mut page, "Resolution");
        for _ in 0..3 {
            page.nav(Nav::Down);
            page.step(Duration::from_millis(16));
            measure(&mut page, "move selection");
        }
        page.nav(Nav::Cancel);
        page.still();
        measure(&mut page, "close list");
    }
}

fn measure(page: &mut Page, label: &str) {
    let now = page.now() + 8_000_000;
    let client = page.client_mut();
    client.prepare(now);
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    let frame = client.frame(now);
    let count = frame
        .menu_paint(frame.layer..frame.bands[kit_frame::frame::Band::LayerCards as usize])
        .count();
    let after = ALLOCATIONS.load(Ordering::Relaxed);
    assert!(frame.ambient_motion && count > 0, "{label}");
    assert_eq!(before, after, "writing and reading {label} allocated");
    page.step(Duration::from_millis(8));
}
