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
use kit_base::data::profiles::PlayerSlot;
use vellum_protocol::protocol::{Combat, PlayerState, PlayerView, Side, Step};
use vellum_protocol::script::Subject;

use super::orb;
use crate::hud::HudIn;
use crate::screens::opening;
use game_table::profiles::Profile;
use kit_base::data::hud::IncomingStyle;
use kit_base::data::profiles::Incoming;
use kit_base::tokens::{color, ratio, size, type_style};
use kit_text::text::TypeStyle;
use kit_ui::element::{
    Anchor, Element, Position, Shadow, Shown, TextAlign, TipPlacement, TipSide, holder, text,
};
use kit_ui::widgets::hover_tip;

use game_table::words::Words;
use vellum_messages::Msg;

/// Each player's orb once a game has a view. The opening fades them like the web's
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
            .children(input.sides().map(|side| match input.pager {
                Some(pager) if side != Side::YOU => badge(view, side, input, pager),
                _ => orb(view, side, input),
            }))
            .children(
                input
                    .sides()
                    .filter_map(|side| inspect_counters(view, side, input)),
            ),
    )
}

/// The stable name of `side`'s orb in the tree.
#[must_use]
pub fn orb_name(side: Side) -> &'static str {
    match side.index() {
        0 => "your orb",
        1 => "opponent's orb",
        2 => "opponent 2's orb",
        3 => "opponent 3's orb",
        4 => "opponent 4's orb",
        _ => "opponent 5's orb",
    }
}

/// The stable name of opponent `side`'s badge in the phone pager's strip.
#[must_use]
pub fn badge_name(side: Side) -> &'static str {
    match side.index() {
        0 | 1 => "opponent's badge",
        2 => "opponent 2's badge",
        3 => "opponent 3's badge",
        4 => "opponent 4's badge",
        _ => "opponent 5's badge",
    }
}

/// A press on an opponent's badge in the phone pager's strip, which shows that opponent's board
/// (`Show::choose_focus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagerMessage {
    Focus(Side),
}

/// Opponent `side`'s badge in the phone pager's strip, in place of their orb: a plate like a
/// designation's (`hud::badges`), the size of `pager`'s badge, with the opponent's life total
/// over its middle (the float `floats::LIFE`, anchored to the badge as to an orb), the number of
/// cards in their hand at its lower left and the commander damage they have dealt the viewer
/// at its lower right. A gold ring marks the active player, and the opponent whose board the
/// table shows has a lighter plate. A press on it shows that opponent's board. MTG Arena has no
/// game of more than two players, so this is listed under "Not seen in Arena".
fn badge(
    view: &PlayerView,
    side: Side,
    input: &HudIn,
    pager: &game_table::table::Pager,
) -> Element {
    let area = pager.badges.get(side).copied().unwrap_or_default();
    let player = view.players.at(side);
    let shown = input.played.unwrap_or(view).players.at(side);
    let active = view.turn.active == side;
    let focused = pager.focus == side;
    let damage: u64 = commander_damage(view, side);
    let small = |words: String, color: [u8; 4]| {
        text(&words)
            .style(type_style::TIP)
            .color(color)
            .text_align(TextAlign::Center)
    };
    let corner = holder()
        .name("badge counts")
        .width(area.width)
        .justify_content(kit_ui::element::Justify::SpaceBetween)
        .padding(BADGE_PADDING)
        .position(Position::Absolute)
        .inset([None, Some(0.0), Some(0.0), Some(0.0)])
        .child(small(player.hand_count.to_string(), color::TEXT_DIM))
        .children((damage > 0).then(|| small(damage.to_string(), color::STAT_DOWN)));
    // The total stands in the badge, over its middle, rather than as a float over an orb: the
    // badge takes a press too, and a float over it would cover its text. The screen is built
    // again as each view is shown, so the total follows the view at rest.
    let target = input.prompt.is_some_and(|prompt| {
        (prompt.marks.iter()).any(|marked| marked.on == Subject::Player { player: side })
    });
    let look = super::LifeLook::from_profile(input.profile);
    // A badge is smaller than an orb's core, so its total is set in the button's type.
    let life =
        super::view::life_total(side, shown.life, (target, true, look)).style(type_style::BUTTON);
    let (ring, width) = if active {
        (color::GOLD, 2.0 * size::MENU_BORDER)
    } else {
        (color::METAL, size::MENU_BORDER)
    };
    let mut element = Element::new(kit_frame::frame::Role::Region)
        .name(badge_name(side))
        .width(area.width)
        .height(area.height)
        .radius(size::TIP_RADIUS)
        .background(if focused { color::SURFACE } else { color::TIP })
        .border((ring, width))
        .selected(focused)
        .align_items(kit_ui::element::Align::Center)
        .justify_content(kit_ui::element::Justify::Center)
        .on_press(PagerMessage::Focus(side))
        .child(life)
        .children((!target).then_some(corner));
    if !target {
        // Top, right, bottom and left: the total stands over the counts along the foot.
        element.style.padding = [0.0, 0.0, BADGE_FOOT, 0.0];
    }
    element.anchor = Some(Anchor::Object(
        anchor_target(Subject::Player { player: side }),
        Vec2::new(0.5, 0.5),
    ));
    element
}

/// The room between a badge's edge and the counts along its foot, in logical points.
const BADGE_PADDING: f32 = 2.0;

/// The room along a badge's foot that its counts stand in, under its life total, in logical
/// points.
const BADGE_FOOT: f32 = 18.0;

/// The commander damage opponent `side`'s commanders have dealt the viewer in `view`
/// (CR 903.10a), summed over their commanders.
fn commander_damage(view: &PlayerView, side: Side) -> u64 {
    let theirs = |slot| {
        view.objects
            .iter()
            .any(|object| object.slot == slot && object.owner == side)
    };
    view.players
        .you()
        .commander_damage
        .iter()
        .filter(|damage| theirs(damage.from))
        .map(|damage| u64::from(damage.amount))
        .sum()
}

/// `side`'s orb as `view` shows it: one element the size of the web's orb art, showing the art
/// (`Shown::Layers`).
fn orb(view: &PlayerView, side: Side, input: &HudIn) -> Element {
    let profile = input.profile;
    let active = view.turn.active == side;
    let life = view.players.at(side).life;
    let units = profile.data().play.life.orb_scale;
    let [_, _, width, height] = orb::ART;
    let mut element = Element::new(kit_frame::frame::Role::Region)
        .name(orb_name(side))
        .width(width * units)
        .height(height * units)
        .selected(active)
        .passes(true)
        .children(incoming(view, side).map(|damage| {
            let art = Vec2::new(width * units, height * units);
            let orb_top = orb_point(side, profile).y - art.y / 2.0;
            incoming_text(
                damage,
                life,
                side,
                (art, input.window.safe_area.top - orb_top),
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
    let player = view.players.at(side);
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
        let name = if side == Side::YOU {
            "inspect your life total"
        } else {
            "inspect opponent's life total"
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
                    side: if side == Side::YOU {
                        TipSide::Above
                    } else {
                        TipSide::Below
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

/// The window y at which `side`'s incoming badge ends, where `incoming_text` stands it: on the rim
/// of the orb toward the table, moved down out of the window's unsafe band. `orb_middle` is the
/// window y of the orb's middle, where the orb element is anchored. A life change that floats
/// beside the orb stays under this, so that its text never overlaps the badge's.
#[must_use]
pub fn incoming_bottom(
    side: Side,
    profile: Profile,
    (safe_top, orb_middle, line): (f32, f32, f32),
) -> f32 {
    let metrics = profile.data().hud.incoming;
    let half = orb::ART[3] * profile.data().play.life.orb_scale / 2.0;
    let rim = if side == Side::YOU {
        metrics.top
    } else {
        metrics.opponent_top
    };
    // As `orb` computes it, relative to the orb's slot rather than to the anchored element.
    let top = rim.max(safe_top - (orb_point(side, profile).y - half));
    orb_middle - half + top + metrics.text * line + 2.0 * metrics.padding_y
}

fn orb_point(side: Side, profile: Profile) -> Vec2 {
    let area = (profile.player_slot(PlayerSlot::Player, side))
        .expect("validated player slot")
        .rect;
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
/// the upper rim for both players, as `.phone-orb .life-incoming` does. The badge's top stays at
/// least `safe_top` below the orb's top, where the window's safe area starts: a phone's
/// opponent orb sits just under the status bar, and a badge on its upper rim would otherwise
/// be drawn under the status bar or the camera cutout.
fn incoming_text(
    damage: i64,
    life: i64,
    side: Side,
    (orb_size, safe_top): (Vec2, f32),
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
    let rim = if side == Side::YOU {
        metrics.top
    } else {
        metrics.opponent_top
    };
    let moved = safe_top > rim;
    let top = rim.max(safe_top);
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
    // A badge moved down out of the window's unsafe band is anchored by its top edge, so larger
    // text grows down, away from the band.
    let (inset_top, inset_bottom) = if top < orb_size.y / 2.0 && !moved {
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
