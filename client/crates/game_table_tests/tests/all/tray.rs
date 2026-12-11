//! A new prompt tray's movement is limited to the cards in that tray.

use game_table::table::{Held, Table, TrayKind, Window};
use kit_base::pose::Curve;
use vellum_protocol::protocol::{CardType, ObjectId, Side, ZoneName};
use vellum_protocol::testing::ViewBuilder;

fn put_back(table: &mut Table, top: Vec<ObjectId>, hand: Vec<ObjectId>, now: u64) {
    let held = Held {
        piles: vec![top, hand],
        rooms: vec![Some(2), None],
        kind: TrayKind::PutBack,
    };
    let poses = table.tray_poses(&held);
    table.lift(held, poses, (now, now + 200), Curve::EASE_OUT);
}

#[test]
fn a_new_tray_cannot_replay_the_movement_of_a_card_from_an_old_tray() {
    let mut hand = ViewBuilder::new();
    let land = hand.card(ZoneName::Hand, Side::YOU, "Island").slot;
    let first = hand.card(ZoneName::Hand, Side::YOU, "Counterspell").slot;
    let second = hand.card(ZoneName::Hand, Side::YOU, "Mana Drain").slot;
    let hand = hand.build();
    let mut table = Table::new(crate::test_data::data(), Window::default());
    table.apply(&hand);
    put_back(&mut table, vec![], vec![land, first, second], 0);
    let rests = table.zone_rests(&hand);
    table.let_go(&rests, (200, Some(1)), Curve::EASE_OUT);
    table.start_let_go(300);
    table.handed_over_tray(Vec::new());

    // The Island is played to the battlefield before the player opens another tray.
    // Its slot still belongs to the same card, but its earlier tray pose is obsolete.
    let mut battlefield = hand;
    let played = battlefield
        .objects
        .iter_mut()
        .find(|card| card.slot == land)
        .unwrap();
    played.zone = ZoneName::Battlefield;
    played.types = vec![CardType::Land];
    battlefield.battlefield.push(land);
    table.apply(&battlefield);
    let slot = usize::from(land.0);
    let rest = table.rest(slot).unwrap();
    assert_eq!(table.drawn_pose(slot, rest, 600), rest);

    put_back(&mut table, vec![], vec![first, second], 600);
    put_back(&mut table, vec![second], vec![first], 900);
    assert_eq!(table.drawn_pose(slot, rest, 900), rest);

    let rests = table.zone_rests(&battlefield);
    table.let_go(&rests, (200, Some(2)), Curve::EASE_OUT);
    assert!(table.letting_go(usize::from(first.0)).is_some());
    assert!(table.letting_go(slot).is_none());
    assert_eq!(table.drawn_pose(slot, rest, 1200), rest);
}

/// A scry's row reads from the library's bottom at the left to its top at the right, as
/// Arena's scry screen does: the bottom's cards, the library's back, then the top's cards,
/// the session's first-listed top card rightmost. A card let go lands on the side of the back
/// it is let go on, at its place in the row.
#[test]
fn a_scry_lays_its_piles_in_one_row_with_the_top_card_rightmost() {
    use game_table::table::{landing, tray_boxes};
    use glam::Vec2;
    use kit_ui::input::Size;

    let [kept, under, bottomed] = [ObjectId(1), ObjectId(2), ObjectId(3)];
    let held = Held {
        piles: vec![vec![bottomed], vec![kept, under]],
        rooms: vec![None, None],
        kind: TrayKind::Scry,
    };
    let mut table = Table::new(crate::test_data::data(), Window::default());
    table.apply(&ViewBuilder::new().build());
    let poses = table.tray_poses(&held);
    let x = |card: ObjectId| {
        let (_, pose) = poses.cards.iter().find(|(slot, _)| *slot == card).unwrap();
        pose.position.x
    };
    let back = poses.library.last().expect("the library's back").position.x;
    assert!(
        x(bottomed) < back,
        "the bottom's card lies left of the library"
    );
    assert!(back < x(under), "the top's cards lie right of it");
    assert!(x(under) < x(kept), "the library's top card lies rightmost");

    let space = crate::reference().tray;
    let size = Size {
        width: 1600.0,
        height: 900.0,
    };
    let boxes = tray_boxes(&held, space, size);
    let [row] = boxes.as_slice() else {
        panic!("one box holds both piles: {boxes:?}");
    };
    let y = row.y + row.height / 2.0;
    let at = |fraction: f32, card| {
        landing(
            &held,
            space,
            size,
            Vec2::new(row.x + row.width * fraction, y),
            card,
        )
    };
    assert_eq!(
        at(0.01, kept),
        Some((0, 1)),
        "the left end: under the bottom's card"
    );
    assert_eq!(
        at(0.99, bottomed),
        Some((1, 0)),
        "the right end: the top card"
    );
    assert_eq!(
        at(0.99, under),
        Some((1, 0)),
        "moved over the top card, it is the top card"
    );
    assert_eq!(
        at(0.99, kept),
        Some((1, 1)),
        "let go where it lies, it stays"
    );
}
