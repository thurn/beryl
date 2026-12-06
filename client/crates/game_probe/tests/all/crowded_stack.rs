//! The uncovered area of each card in a crowded fan, such as thirty copies of a spell on the
//! stack, holds only points where a press reaches that card.
//!
//! The cell grid (`kit_scene::hit::grid`) cuts each card into thousands of cells here. A change
//! that leaves out an element covering part of a cell, such as testing a cell against fewer
//! candidates to save time, makes that part count as uncovered, and a press there would reach
//! the covering card instead.

use beryl_protocol::protocol::{Side, ZoneName};
use game_table::table::Place;
use glam::Vec2;
use kit_frame::frame::{ElementId, Frame, FrameBuilder, NameRef, Resolved, Role, StateBits};
use kit_scene::hit::{free_rect, hit, is_within, uncovered};
use kit_ui::input::{Rect, Size, Tier};

const STACK: Place = Place::Card {
    zone: ZoneName::Stack,
    side: Side::You,
    row: None,
};

/// A card whose box starts at `x`, `y`, drawn leaning as a card on the table is in perspective
/// when `lean` is not zero.
fn card(id: u32, x: f32, y: f32, depth: f32, lean: f32) -> Resolved {
    let (right, bottom) = (x + 96.0, y + 134.0);
    Resolved {
        id: ElementId(id),
        parent: u32::MAX,
        role: Role::Card,
        name: NameRef::default(),
        place: STACK.into(),
        pose: Some(kit_base::pose::Pose::default()),
        corners: [
            Vec2::new(x, bottom),
            Vec2::new(right, bottom),
            Vec2::new(right - lean, y),
            Vec2::new(x + lean, y),
        ],
        depth,
        opacity: 1.0,
        clip: None,
        interactive: true,
        state: StateBits::default(),
        face: Some(1),
        count: 1,
        annotations: Default::default(),
    }
}

/// Thirty cards fanned down and to the right, each nearer than the one before except every
/// seventh, which is drawn behind its neighbours. Every third card leans.
fn fan() -> Frame {
    let mut frame = Frame::with_capacity(30, 0, 4096);
    frame.labels = &game_hud::labels::GAME_LABELS;
    let mut builder = FrameBuilder::new(
        &mut frame,
        Tier::Baseline,
        crate::test_data::data().card.size(),
    );
    for n in 0..30_u32 {
        let depth = if n % 7 == 3 { 50.0 } else { 40.0 - n as f32 };
        let lean = if n % 3 == 0 { 6.0 } else { 0.0 };
        let (x, y) = (100.0 + n as f32 * 13.0, 80.0 + n as f32 * 9.0);
        builder.resolved("Grapeshot", card(n + 1, x, y, depth, lean));
    }
    builder.finish();
    frame
}

/// The centre of `rect` and points just inside its corners.
fn points(rect: Rect) -> [Vec2; 5] {
    let inset = 0.5_f32.min(rect.width / 4.0).min(rect.height / 4.0);
    let (left, right) = (rect.x + inset, rect.x + rect.width - inset);
    let (top, bottom) = (rect.y + inset, rect.y + rect.height - inset);
    [
        Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0),
        Vec2::new(left, top),
        Vec2::new(right, top),
        Vec2::new(right, bottom),
        Vec2::new(left, bottom),
    ]
}

#[test]
fn each_card_in_a_crowded_fan_is_reached_all_over_its_uncovered_area() {
    let frame = fan();
    let mut measured = 0;
    for index in 0..frame.resolved.len() as u32 {
        for (how, found) in [
            ("uncovered", uncovered(&frame, index)),
            ("free_rect", free_rect(&frame, index, Size::default())),
        ] {
            let Some(rect) = found else {
                continue;
            };
            measured += 1;
            for point in points(rect) {
                let reached = hit(&frame, point);
                assert!(
                    reached.is_some_and(|at| is_within(&frame, at, index)),
                    "{how} of card {index} is {rect:?}, but a press at {point} reaches {reached:?}"
                );
            }
        }
    }
    // Every card shows a strip or more, so each is measured both ways.
    assert_eq!(measured, 2 * frame.resolved.len());
}
