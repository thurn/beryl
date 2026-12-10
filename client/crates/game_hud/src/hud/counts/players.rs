//! Each player's life orb, beside their side of the table: the web interface's `LifeOrb`,
//! `Thinking` and `Incoming` (`ui/src/components/Player.tsx`, `ui/src/game/Life.tsx`) as the
//! web's `Hud` places them (`ui/src/stage/Chrome.tsx`).
//!
//! - The orb is the web's art (`orb`): a dark cushion in a bevelled grey bezel, a gold
//!   ring under it toward its player's edge, and the active player's flare. Its art's middle
//!   is the point where the table's layout puts the player's life total (`Layout::players`),
//!   which on a phone follows the table as it raises the viewer's total over a hand of several
//!   rows.
//! - The total itself is not part of the orb. It is the float `floats::LIFE`, drawn over the
//!   orb's middle (`hud::counts`), because a total changes as its `count` step begins, in the
//!   middle of a script, and a float can show a total laid out ahead without a frame laying
//!   anything out. The screen is rebuilt only when an update arrives, which would show the
//!   change late. The mana pool is a float for the same reason.
//! - While the opponent is deciding, a turning spinner stands under their orb: a float of its own,
//!   hidden while the step banner is up (`hud::banner`).
//! - From the declaration of attackers until combat damage is dealt, the combat damage a
//!   player stands to take is a badge on the rim of their orb toward the table, solid red when
//!   it would be lethal: the web's `.life-incoming` (`ui/src/screens/styles/table.css`, and
//!   `.phone-orb .life-incoming` in `ui/src/mobile/phone.css` on a phone).

use crate::hud::anchors::anchor_target;
use game_art::badges::compact_unsigned;
use glam::Vec2;
use kit_base::data::profiles::SlotName;
use vellum_protocol::protocol::{Combat, PlayerState, PlayerView, Side, Step};
use vellum_protocol::script::Subject;

use super::orb;
use crate::hud::HudIn;
use crate::screens::opening;
use game_table::profiles::Profile;
use kit_base::data::hud::IncomingStyle;
use kit_base::data::profiles::Incoming;
use kit_base::tokens::{ratio, size, type_style};
use kit_text::text::TypeStyle;
use kit_ui::element::{
    Anchor, Element, Position, Shadow, Shown, TextAlign, TipPlacement, TipSide, holder, text,
};
use kit_ui::widgets::hover_tip;

use game_table::words::Words;
use vellum_messages::Msg;

/// Both orbs once a game has a view. The opening fades them like the web's
/// `.table-dimmed[data-opening] [data-life]` rule, before the backdrop is drawn over them.
#[must_use]
pub fn players(input: &HudIn) -> Option<Element> {
    let view = input.view?;
    let opacity = if opening::shown(input) {
        ratio::OPENING_HUD_OPACITY
    } else {
        1.0
    };
    Some(
        holder()
            .name("players")
            .opacity(opacity)
            .children([Side::YOU, Side::OPPONENT].map(|side| orb(view, side, input)))
            .children(
                [Side::YOU, Side::OPPONENT]
                    .into_iter()
                    .filter_map(|side| inspect_counters(view, side, input)),
            ),
    )
}

/// The stable name of `side`'s orb in the tree.
#[must_use]
pub fn orb_name(side: Side) -> &'static str {
    match side {
        Side::YOU => "your orb",
        Side::OPPONENT => "opponent's orb",
        _ => unreachable!("two seats"),
    }
}

/// `side`'s orb as `view` shows it: one element the size of the web's orb art, showing the art
/// (`Shown::Layers`).
fn orb(view: &PlayerView, side: Side, input: &HudIn) -> Element {
    let profile = input.profile;
    let active = view.turn.active == side;
    let life = match side {
        Side::YOU => view.players.you.life,
        Side::OPPONENT => view.players.opponent.life,
        _ => unreachable!("two seats"),
    };
    let units = profile.data().play.life.orb_scale;
    let [_, _, width, height] = orb::ART;
    let mut element = Element::new(kit_frame::frame::Role::Region)
        .name(orb_name(side))
        .width(width * units)
        .height(height * units)
        .selected(active)
        .passes(true)
        .children(incoming(view, side).map(|damage| {
            incoming_text(
                damage,
                life,
                side,
                Vec2::new(width * units, height * units),
                (profile.data().hud.incoming, input.data.hud.incoming),
                input.words,
            )
        }));
    element.shows = Some(Shown::Layers(orb::artwork(side, active, units)));
    let middle = Vec2::new(0.5, 0.5);
    element.anchor = Some(Anchor::Object(
        anchor_target(Subject::Player { player: side }),
        middle,
    ));
    element
}

/// Inspection of the orb names the counters without reserving room for their full names.
fn inspect_counters(view: &PlayerView, side: Side, input: &HudIn) -> Option<Element> {
    if opening::shown(input) {
        return None;
    }
    let player = match side {
        Side::YOU => &view.players.you,
        Side::OPPONENT => &view.players.opponent,
        _ => unreachable!("two seats"),
    };
    let listed = player
        .named_counters
        .iter()
        .filter(|counter| counter.count != 0)
        .map(|counter| {
            let count = counter.count;
            input
                .words
                .format(&Msg::hud_counts_counter(count, counter.name.as_str()))
        })
        .chain(completed_dungeons(player, input.words))
        .collect::<Vec<_>>();
    (!listed.is_empty()).then(|| {
        let name = match side {
            Side::YOU => "inspect your life total",
            Side::OPPONENT => "inspect opponent's life total",
            _ => unreachable!("two seats"),
        };
        let role = kit_frame::frame::Role::Region;
        let scale = input.profile.data().play.life.orb_scale;
        let mut target = holder()
            .name(name)
            .width(size::ORB_WIDTH * scale)
            .height(size::ORB_HEIGHT * scale)
            .passes(true)
            .child(hover_tip(
                listed.join(" · "),
                name,
                input.data.flat.tooltip,
                TipPlacement {
                    target: role,
                    side: match side {
                        Side::YOU => TipSide::Above,
                        Side::OPPONENT => TipSide::Below,
                        _ => unreachable!("two seats"),
                    },
                },
            ));
        target.anchor = Some(Anchor::Object(
            anchor_target(Subject::Player { player: side }),
            Vec2::splat(0.5),
        ));
        target
    })
}

/// The count and names of the dungeons a player has completed (CR 309.7), as the inspection
/// of their life total lists them beside their counters, once they have completed one, so a
/// player can see whether Acererak the Archlich's Tomb of Annihilation is among them.
fn completed_dungeons(player: &PlayerState, words: &Words) -> Option<String> {
    let count = player.completed_dungeons;
    (count > 0).then(|| {
        words.format(&Msg::hud_counts_dungeons(
            i64::from(count),
            player.completed_dungeon_names.join(", "),
        ))
    })
}

/// The middle of `side`'s core in a window, in logical points: where the life total and the
/// step stops centre on the orb, a few points off the middle of its art (`orb::face_offset`).
#[must_use]
pub fn face_centre(side: Side, profile: Profile) -> Vec2 {
    let units = profile.data().play.life.orb_scale;
    orb_point(side, profile) + Vec2::new(0.0, orb::face_offset(side) * units)
}

fn orb_point(side: Side, profile: Profile) -> Vec2 {
    let name = match side {
        Side::YOU => SlotName::PlayerYou,
        Side::OPPONENT => SlotName::PlayerOpponent,
        _ => unreachable!("two seats"),
    };
    let area = profile.slot(name).expect("validated player slot").rect;
    Vec2::new(area.x + area.width / 2.0, area.y + area.height / 2.0)
}

/// The incoming badge's colors, from `.life-incoming` in `ui/src/screens/styles/table.css`:
/// a dark pill with a faint red ring and pale red numerals.
const INCOMING_FILL: [u8; 4] = [24, 21, 19, 217];
const INCOMING_RING: [u8; 4] = [255, 120, 90, 140];
const INCOMING_INK: [u8; 4] = [255, 154, 122, 255];
/// A lethal badge's, from `.life-incoming-lethal`: solid red with a pale ring, a red glow
/// around it and white numerals.
const LETHAL_FILL: [u8; 4] = [179, 38, 30, 255];
const LETHAL_RING: [u8; 4] = [255, 180, 168, 255];
const LETHAL_GLOW: [u8; 4] = [230, 40, 30, 191];
const LETHAL_INK: [u8; 4] = [255, 255, 255, 255];

/// The combat damage `damage` that `side`, at `life`, stands to take, as the web's `Incoming`
/// writes it ("−3", or "0") on a badge on the rim of their orb toward the table: the upper rim
/// for the viewer and the lower for the opponent, as `.life-incoming` places it, a fixed
/// distance right of the middle of the orb's art, whose size is `orb_size`. A phone puts it on
/// the upper rim for both players, as `.phone-orb .life-incoming` does.
fn incoming_text(
    damage: i64,
    life: i64,
    side: Side,
    orb_size: Vec2,
    (metrics, style): (Incoming, IncomingStyle),
    words: &Words,
) -> Element {
    let lethal = damage > 0 && damage >= life;
    let label = if damage >= 10_000 {
        format!("\u{2212}{}", compact_unsigned(damage.cast_unsigned()))
    } else if damage > 0 {
        words.format(&Msg::hud_counts_incoming(damage))
    } else {
        "0".to_owned()
    };
    let top = match side {
        Side::YOU => metrics.top,
        Side::OPPONENT => metrics.opponent_top,
        _ => unreachable!("two seats"),
    };
    let Incoming {
        left,
        min_width,
        padding_x,
        padding_y,
        text: text_size,
        ..
    } = metrics;
    let (fill, ring, ink) = if lethal {
        (LETHAL_FILL, LETHAL_RING, LETHAL_INK)
    } else {
        (INCOMING_FILL, INCOMING_RING, INCOMING_INK)
    };
    let mut shadows = vec![Shadow::new(0.0, 0.0, 0.0, ring).spread(1.0).inset()];
    if lethal {
        shadows.push(Shadow::new(0.0, 0.0, style.lethal_glow_blur, LETHAL_GLOW));
    }
    // An upper-rim badge is anchored by its bottom edge so enlarged text grows upward away from
    // the orb and step stops instead of overlapping them, while staying pixel-identical at 100%.
    let base_height = text_size * style.line + 2.0 * padding_y;
    let (inset_top, inset_bottom) = if top < orb_size.y / 2.0 {
        (None, Some(orb_size.y - (top + base_height)))
    } else {
        (Some(top), None)
    };
    let mut element = text(&label)
        .name(&format!(
            "{damage} combat damage{}",
            if lethal { ", lethal" } else { "" }
        ))
        // The size and line height come from `data/client/hud.json`.
        .style(TypeStyle {
            size: text_size,
            line_height: style.line,
            ..type_style::DAMAGE_BADGE
        })
        .text_align(TextAlign::Center)
        .position(Position::Absolute)
        .inset([inset_top, None, inset_bottom, Some(orb_size.x / 2.0 + left)])
        .min_width(min_width)
        .background(fill)
        // `border-radius: 999px`: half the badge's height rounds its ends fully.
        .radius(text_size * style.line / 2.0 + padding_y)
        .box_shadow(shadows)
        .color(ink);
    element.style.padding = [padding_y, padding_x, padding_y, padding_x];
    element
}

/// The combat damage `side` stands to take from the creatures attacking them that `view` shows
/// unblocked, or `None` outside the declare attackers and declare blockers steps or if none
/// attacks them, as the web's `incoming` (`ui/src/game/combat.ts`) counts it.
///
/// [CR 510.1b]: "An unblocked creature assigns its combat damage to the player, planeswalker,
/// or battle it's attacking." A blocked creature deals the player none, and each unblocked one
/// deals its power once. An attacker whose attack is still being declared
/// (`pending_attackers`) is not counted yet.
///
/// [CR 510.1b]: https://yawgatog.com/resources/magic-rules/#R5101b
#[must_use]
pub fn incoming(view: &PlayerView, side: Side) -> Option<i64> {
    if !matches!(
        view.turn.step,
        Step::DeclareAttackers | Step::DeclareBlockers
    ) {
        return None;
    }
    let pending = view.pending_attackers.as_deref().unwrap_or_default();
    let mut total = None;
    for object in &view.objects {
        let Some(Combat::Attacking {
            planeswalker: None,
            target_departed,
            blocked,
        }) = &object.combat
        else {
            continue;
        };
        if *target_departed == Some(true)
            || pending.contains(&object.slot)
            || object.controller == side
        {
            continue;
        }
        let power = if *blocked {
            0
        } else {
            let per_attacker = object.pt.as_ref().map_or(0, |pt| pt.power.max(0));
            let copies = i64::try_from(object.count.max(1)).unwrap_or(i64::MAX);
            per_attacker.saturating_mul(copies)
        };
        total = Some(total.unwrap_or(0i64).saturating_add(power));
    }
    total
}
