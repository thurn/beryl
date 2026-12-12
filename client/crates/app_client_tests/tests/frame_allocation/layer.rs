//! Flat-layer cases for the frame allocation counter.

use std::sync::atomic::Ordering;

use app_client::driver::{OPEN, Page, Recording};
use game_table::table::Table;
use glam::Vec2;
use kit_frame::frame::{Frame, FrameBuilder};
use kit_ui::element::{floats, text};
use kit_ui::input::{Size, Tier};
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

/// The menu and its fallback boxes share a preallocated frame.
pub(super) fn menu_frames_allocate_nothing() {
    let messages = vec![
        FixtureMessage::response(LIST_AGENTS, &Vec::<vellum_protocol::AgentView>::new()),
        FixtureMessage::Event {
            event: OPEN.to_owned(),
            payload: "amethyst".into(),
        },
    ];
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
    page.still();
    let client = page.client_mut();
    for now in [1_000_000_000, 1_016_000_000] {
        client.prepare(now);
        let before = ALLOCATIONS.load(Ordering::Relaxed);
        let frame = client.frame(now);
        let count = frame
            .menu_paint(frame.layer..frame.bands[kit_frame::frame::Band::LayerCards as usize])
            .count();
        let after = ALLOCATIONS.load(Ordering::Relaxed);
        assert!(frame.menu_faces.len() >= 5 && count >= 5);
        assert_eq!(before, after, "writing and reading the menu allocated");
    }
}
