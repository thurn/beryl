//! Crowd both creature rows with attached permanents, some tapped, including one host with
//! linked exile.

use kit_probe::agent::checks::{on_screen, reachable};
use vellum_protocol::protocol::{CardType, Side, ZoneName};
use vellum_protocol::testing::ViewBuilder;

use super::table_compact::{bounds, card_faults, compact_sizes, compact_window, frame_in};

#[test]
fn a_row_of_equipped_creatures_keeps_its_targets_reachable() {
    let mut board = ViewBuilder::new();
    for side in [Side::YOU, Side::OPPONENT] {
        for index in 0..8 {
            let creature = board.card(ZoneName::Battlefield, side, &format!("Creature {index}"));
            creature.types = vec![CardType::Creature];
            creature.tapped = index % 2 == 0;
            let host = creature.slot;
            let equipment = board.card(ZoneName::Battlefield, side, "Equipment");
            equipment.types = vec![CardType::Artifact];
            equipment.attached_to = Some(host);
            // A tapped attachment lies sideways, under both tapped and untapped hosts.
            equipment.tapped = index % 3 == 0;
            if index == 0 {
                let equipment = board.card(ZoneName::Battlefield, side, "Second Equipment");
                equipment.types = vec![CardType::Artifact];
                equipment.attached_to = Some(host);
                let aura = board.card(ZoneName::Battlefield, side, "Aura");
                aura.types = vec![CardType::Enchantment];
                aura.attached_to = Some(host);
                let held = board.card(ZoneName::Exile, side, "Held in exile");
                held.exiled_by = Some(host);
            }
        }
    }
    for (width, height) in compact_sizes().into_iter().chain([(1600.0, 900.0)]) {
        let window = compact_window(width, height);
        let frame = frame_in(window, &board);
        for check in [on_screen, reachable] {
            let faults = card_faults(&frame, window, check);
            assert!(faults.is_empty(), "{width}x{height}: {faults:?}");
        }
    }
}

#[test]
fn the_held_card_stays_next_to_its_host_in_a_compact_window() {
    let mut board = ViewBuilder::new();
    let creature = board.card(ZoneName::Battlefield, Side::YOU, "Host");
    creature.types = vec![CardType::Creature];
    let host = creature.slot;
    board
        .card(ZoneName::Battlefield, Side::YOU, "Neighbor")
        .types = vec![CardType::Creature];
    let held = board.card(ZoneName::Exile, Side::YOU, "Held in exile");
    held.exiled_by = Some(host);
    let held = held.slot;
    for (name, kind) in [
        ("First Equipment", CardType::Artifact),
        ("Second Equipment", CardType::Artifact),
        ("Aura", CardType::Enchantment),
    ] {
        let attachment = board.card(ZoneName::Battlefield, Side::YOU, name);
        attachment.types = vec![kind];
        attachment.attached_to = Some(host);
    }
    let frame = frame_in(compact_window(393.0, 759.0), &board);
    let rect = |slot: vellum_protocol::protocol::ObjectId| {
        bounds(
            frame
                .resolved
                .iter()
                .find(|card| card.id.0 == u32::from(slot.0))
                .expect("visible card"),
        )
    };
    let [host_left, ..] = rect(host);
    let [held_left, _, held_right, _] = rect(held);
    assert!(held_left < host_left && host_left < held_right);
}

/// A tapped Equipment between two untapped ones lies sideways, wider than they are, and must
/// not cover the strip of the one behind it. When it did, the row could not give every tuck a
/// strip and scrolled, so a roomy row hid the host and its attachments entirely. A scrolled row
/// hides groups on purpose, so the generic on-screen and reachable checks cannot see this: the
/// test asks that every card is drawn.
#[test]
fn a_tapped_equipment_leaves_the_others_and_their_host_drawn() {
    let mut board = ViewBuilder::new();
    let creature = board.card(ZoneName::Battlefield, Side::YOU, "Host");
    creature.types = vec![CardType::Creature];
    let host = creature.slot;
    let mut slots = vec![host];
    for (name, tapped) in [("First", false), ("Second", true), ("Third", false)] {
        let equipment = board.card(ZoneName::Battlefield, Side::YOU, name);
        equipment.types = vec![CardType::Artifact];
        equipment.attached_to = Some(host);
        equipment.tapped = tapped;
        slots.push(equipment.slot);
    }
    let neighbor = board.card(ZoneName::Battlefield, Side::YOU, "Neighbor");
    neighbor.types = vec![CardType::Creature];
    slots.push(neighbor.slot);
    let frame = frame_in(compact_window(1600.0, 900.0), &board);
    for slot in slots {
        assert!(
            frame
                .resolved
                .iter()
                .any(|card| card.id.0 == u32::from(slot.0)),
            "card {slot:?} is not drawn"
        );
    }
}
