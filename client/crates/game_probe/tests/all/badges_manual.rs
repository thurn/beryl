//! The manual table's badges on a permanent (docs/ui-conventions.md, "Manual counters and
//! untap flags"): a named counter wears its shortened name before its count, in a row above the
//! plaque, and a permanent that doesn't untap wears a lock in its top left corner. A
//! planeswalker that is also a creature shows its loyalty in a disc beside its power and
//! toughness ("A planeswalker that becomes a creature").

use crate::badges::{badged, glyphs_of, table_records};
use crate::common::{MS, empty_frame, frame, show};
use game_table::table::badges::{name_style, style};
use glam::Vec2;
use kit_frame::frame::{Frame, Material};
use vellum_protocol::GameUpdate;
use vellum_protocol::protocol::{
    CardType, Counter, CounterView, NamedCounter, ObjectId, PowerToughness, Side, ZoneName,
};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder};

/// A relic on the viewer's battlefield with `counters` and, if `locked`, flagged as skipping
/// its untap, at rest, and its slot.
fn relic(counters: &[(&str, i32)], locked: bool) -> (GameUpdate, ObjectId) {
    let mut builder = ViewBuilder::new();
    let relic = builder.card(ZoneName::Battlefield, Side::You, "Relic");
    relic.types = vec![CardType::Artifact];
    relic.named_counters = (counters.iter())
        .map(|&(name, count)| NamedCounter {
            name: name.to_owned(),
            count: i64::from(count),
        })
        .collect();
    relic.doesnt_untap = locked;
    let slot = relic.slot;
    let mut update = builder.update();
    update.view.script = Some(ScriptBuilder::reset().build());
    (update, slot)
}

/// The corners on the screen of the card in `slot` in `frame`.
fn corners(frame: &Frame, slot: ObjectId) -> [Vec2; 4] {
    (frame.resolved.iter())
        .find(|element| element.id.0 == u32::from(slot.0))
        .expect("the card is drawn")
        .corners
}

#[test]
fn a_named_counter_wears_its_shortened_name_before_its_count() {
    let (update, _) = relic(&[("Corruption", 2), ("Ki", 4)], false);
    let mut show = badged(show(), &update);
    let drawn = frame(&mut show, &mut empty_frame(), 100 * MS);
    // Records are drawn farthest first, so read them as rows: the lower row first, each left
    // to right on the screen.
    let camera = show.table().camera();
    let mut records: Vec<(u16, Vec2)> = table_records(&drawn, Material::Glyph)
        .into_iter()
        .map(|(glyph, at)| (glyph, camera.to_screen(at)))
        .collect();
    records.sort_by(|a, b| {
        let row = |at: Vec2| (at.y / 10.0).round();
        row(b.1).total_cmp(&row(a.1)).then(a.1.x.total_cmp(&b.1.x))
    });
    let glyphs: Vec<u16> = records.into_iter().map(|(glyph, _)| glyph).collect();
    let mut expected = glyphs_of(
        "Corru\u{2026}",
        name_style(&crate::test_data::data().badges),
    );
    expected.extend(glyphs_of("2", style(&crate::test_data::data().badges)));
    expected.extend(glyphs_of(
        "Ki",
        name_style(&crate::test_data::data().badges),
    ));
    expected.extend(glyphs_of("4", style(&crate::test_data::data().badges)));
    assert_eq!(
        glyphs, expected,
        "a name past six letters is cut to five and an ellipsis, a shorter one is whole"
    );
    let panels = table_records(&drawn, Material::Panel).len();
    assert_eq!(panels, 2, "a badge for each named counter");
}

#[test]
fn a_permanent_that_doesnt_untap_wears_a_lock_in_its_top_left_corner() {
    let (update, slot) = relic(&[], true);
    let mut locked = badged(show(), &update);
    let drawn = frame(&mut locked, &mut empty_frame(), 100 * MS);
    let icons = table_records(&drawn, Material::Icon);
    assert_eq!(icons.len(), 1, "one lock");
    let camera = locked.table().camera();
    let lock = camera.to_screen(icons[0].1);
    let card = corners(&drawn, slot);
    let (low, high) = card.iter().fold(
        (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
        |(low, high), corner| (low.min(*corner), high.max(*corner)),
    );
    let share = (lock - low) / (high - low);
    assert!(
        share.x > 0.0 && share.x < 0.3 && share.y > 0.0 && share.y < 0.3,
        "the lock at {lock} lies in the top left of the card, from {low} to {high}"
    );

    let (update, _) = relic(&[("Corruption", 2)], true);
    let mut locked = badged(show(), &update);
    let drawn = frame(&mut locked, &mut empty_frame(), 100 * MS);
    assert_eq!(table_records(&drawn, Material::Icon).len(), 1);
    assert_eq!(
        table_records(&drawn, Material::Glyph).len(),
        7,
        "the lock leaves room for a named counter's badge"
    );

    let (update, _) = relic(&[], false);
    let mut unlocked = badged(show(), &update);
    let drawn = frame(&mut unlocked, &mut empty_frame(), 100 * MS);
    assert!(
        table_records(&drawn, Material::Icon).is_empty(),
        "a permanent that untaps wears no lock"
    );
}

/// Kaito, Bane of Nightmares with two loyalty counters on the viewer's battlefield, a 3/4
/// creature as on his controller's turn when `creature`, at rest.
fn kaito(creature: bool) -> GameUpdate {
    let mut builder = ViewBuilder::new();
    let kaito = builder.card(
        ZoneName::Battlefield,
        Side::You,
        "Kaito, Bane of Nightmares",
    );
    kaito.types = if creature {
        vec![CardType::Creature]
    } else {
        vec![CardType::Planeswalker]
    };
    kaito.pt = creature.then_some(PowerToughness {
        power: 3,
        toughness: 4,
    });
    kaito.counters = vec![CounterView {
        kind: Counter::Loyalty,
        count: 2,
    }];
    let mut update = builder.update();
    update.view.script = Some(ScriptBuilder::reset().build());
    update
}

#[test]
fn a_planeswalker_that_is_a_creature_shows_its_loyalty_beside_its_power_and_toughness() {
    let mut walker = badged(show(), &kaito(false));
    let drawn = frame(&mut walker, &mut empty_frame(), 100 * MS);
    assert_eq!(
        table_records(&drawn, Material::Glyph).len(),
        1,
        "a planeswalker's plaque shows its loyalty alone"
    );
    let mut creature = badged(show(), &kaito(true));
    let drawn = frame(&mut creature, &mut empty_frame(), 100 * MS);
    assert_eq!(
        table_records(&drawn, Material::Glyph).len(),
        4,
        "the plaque says 3/4 and a disc says 2"
    );
}

/// Grist, the Hunger Tide in `zone` on the viewer's side, at rest. Off the battlefield its own
/// ability makes it a 1/1 Insect creature, and the view tells those numbers; on the battlefield
/// it is a planeswalker alone, with three loyalty counters.
fn grist(zone: ZoneName) -> GameUpdate {
    let mut builder = ViewBuilder::new();
    let grist = builder.card(zone, Side::You, "Grist, the Hunger Tide");
    if zone == ZoneName::Battlefield {
        grist.types = vec![CardType::Planeswalker];
        grist.counters = vec![CounterView {
            kind: Counter::Loyalty,
            count: 3,
        }];
    } else {
        grist.types = vec![CardType::Creature, CardType::Planeswalker];
        grist.pt = Some(PowerToughness {
            power: 1,
            toughness: 1,
        });
    }
    let mut update = builder.update();
    update.view.script = Some(ScriptBuilder::reset().build());
    update
}

/// MTG Arena shows Grist on the stack with a 1/1 plaque in place of its loyalty shield, and
/// the shield's 3 once it has entered (`XYkigNjhINU 31:59.0`).
#[test]
fn grist_wears_its_power_and_toughness_off_the_battlefield_and_its_loyalty_on_it() {
    let mut spell = badged(show(), &grist(ZoneName::Stack));
    let drawn = frame(&mut spell, &mut empty_frame(), 100 * MS);
    let glyphs: Vec<u16> = (table_records(&drawn, Material::Glyph).into_iter())
        .map(|(glyph, _)| glyph)
        .collect();
    let style = style(&crate::test_data::data().badges);
    assert_eq!(
        glyphs.len(),
        3,
        "on the stack the plaque says 1/1 and nothing more: {glyphs:?}"
    );
    let mut walker = badged(show(), &grist(ZoneName::Battlefield));
    let drawn = frame(&mut walker, &mut empty_frame(), 100 * MS);
    let glyphs: Vec<u16> = (table_records(&drawn, Material::Glyph).into_iter())
        .map(|(glyph, _)| glyph)
        .collect();
    assert_eq!(
        glyphs,
        glyphs_of("3", style),
        "on the battlefield the plaque says its loyalty alone"
    );
}
