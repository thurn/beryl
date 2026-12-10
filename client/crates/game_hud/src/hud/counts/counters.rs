//! The named counter badges that stand beside each player's life orb.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use game_art::badges::compact_signed;
use game_play::hud::counts::index;
use game_table::table::{HudAnchor, Table, badges::counter_label};
use glam::Vec2;
use kit_base::tokens::{color, ratio, size, type_style};
use kit_frame::frame::Role;
use kit_fx::effects::EffectRun;
use kit_text::text::{TypeStyle, fonts::Font};
use kit_ui::element::{Align, Element, floats, holder, text};
use kit_ui::layout::{FloatLook, Layer};
use vellum_protocol::protocol::{NamedCounter, Side};

fn key(counters: &[NamedCounter<i64>]) -> u64 {
    let mut key = DefaultHasher::new();
    for counter in counters {
        counter.name.hash(&mut key);
        counter.count.hash(&mut key);
    }
    key.finish()
}

pub(super) fn prepare(layer: &mut Layer, side: Side, rows: &[Rc<[NamedCounter<i64>]>]) {
    let id = floats::PLAYER_COUNTERS[index(side)];
    layer.forget_prepared(id, |prepared| rows.iter().any(|row| key(row) == prepared));
    for row in rows {
        layer.prepare(id, key(row), || view(side, row));
    }
}

fn view(side: Side, counters: &[NamedCounter<i64>]) -> Element {
    let whose = match side {
        Side::YOU => "your",
        Side::OPPONENT => "opponent's",
        _ => unreachable!("two seats"),
    };
    // Energy stands closest to the orb, giving the streak a stable endpoint even when the
    // player has other counters.
    let ordered = [true, false].into_iter().flat_map(|energy| {
        counters
            .iter()
            .filter(move |counter| counter.count != 0 && (counter.name == "energy") == energy)
    });
    holder()
        .name(&format!("{whose} counters"))
        .align_items(Align::Center)
        .gap(size::PLAYER_COUNTER_GAP)
        .passes(true)
        .children(ordered.map(|counter| {
            let label = if counter.name == "energy" {
                text("\u{e907}").style(TypeStyle {
                    font: Font::Symbols,
                    ..type_style::POOL_COUNT
                })
            } else {
                text(&counter_label(&counter.name)).style(type_style::POOL_COUNT)
            };
            Element::new(Role::Region)
                .name(&format!("{} counter: {}", counter.name, counter.count))
                .background(color::TIP)
                .border((color::METAL, 1.0))
                .radius(size::PLAYER_COUNTER_RADIUS)
                .min_width(size::PLAYER_COUNTER_WIDTH)
                .padding(2.0)
                .align_items(Align::Center)
                .gap(1.0)
                .child(label)
                .child(text(&compact_signed(counter.count)).style(type_style::POOL_COUNT))
        }))
}

pub(super) fn write(
    layer: &mut Layer,
    side: Side,
    row: Option<&[NamedCounter<i64>]>,
    shown: &mut Option<u64>,
    (table, opacity): (&Table, f32),
    (effects, now): (&[EffectRun], u64),
) {
    let id = floats::PLAYER_COUNTERS[index(side)];
    let wanted = row.map(key);
    if wanted != *shown {
        super::show(layer, id, wanted, || row.map(|row| view(side, row)));
        *shown = wanted;
    }
    if wanted.is_none() {
        return;
    }
    let target = game_table::effect::player_counters(side);
    let pulse = effects.iter().find_map(|effect| {
        (effect.on == target && effect.definition.name.as_ref() == "pulse")
            .then(|| effect.elapsed(now))
            .flatten()
    });
    let scale = pulse.map_or(1.0, |progress| {
        1.0 + ratio::PLAYER_COUNTER_PULSE * (1.0 - progress)
    });
    layer.anchor_float(
        id,
        HudAnchor::Life(side).at(
            Vec2::ZERO,
            Vec2::new(0.0, 0.5),
            table.counter_offset(side) - Vec2::X * size::PLAYER_COUNTER_WIDTH / 2.0,
        ),
        FloatLook {
            scale,
            opacity,
            ..FloatLook::default()
        },
    );
}
