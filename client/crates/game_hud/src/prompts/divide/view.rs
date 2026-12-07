//! The prompt shape `Divide`: an amount divided among recipients, such as damage among a
//! spell's targets.
//!
//! The session opens the prompt with the least share on each recipient. Over each recipient
//! the flat layer shows its share, between a button that gives it one more and one that takes
//! one away, as the web interface's `Shares` (`ui/src/stage/Choose.tsx`) draws them (on the
//! phone the buttons stand beside the card instead, `edge_share`); each
//! sends the session `Click::Number` with the share it asks for, and the session's reply
//! brings the division as it now stands. The prompt bar says how much is not yet given out.
//! Each recipient wears the target mark the session sends, with an arrow to it from the spell
//! or ability that asks, which the client begins and ends itself (`own`).

use super::Divide;
use crate::hud::anchors::anchor_target;
use kit_base::data::profiles::SlotName;

use beryl_messages::Msg;
use beryl_protocol::prompt::{Click, PromptView, ShapeBody, Share};
use beryl_protocol::protocol::{ObjectId, Side};
use beryl_protocol::script::Subject;
use game_table::words::Words;
use glam::Vec2;

use crate::hud::HudIn;
use crate::hud::placement_scene::{Group, PlacementScene, inset, rect};
use crate::prompts::feature::Details;
use kit_base::tokens::{color, ratio, size, space, type_style};
use kit_frame::frame::ElementId;
use kit_scene::{
    Slot,
    hit::{contains, intersection},
};
use kit_ui::element::{Align, Anchor, Element, TextAlign, column, row, text};
use kit_ui::input::Rect;
use kit_ui::widgets::{icon_button, icons};

/// What the flat layer shows for `prompt`: the prompt bar, with how much is not yet given out
/// after what it asks, as the web's `Asks` (`ui/src/stage/PromptBar.tsx`) writes it, and the
/// share of each recipient that is an object. A share is laid out at its recipient, out of the
/// bar's flow (`layout::anchor`).
pub(super) fn view(prompt: &PromptView, input: &HudIn, bar: Element) -> Element {
    let ShapeBody::Divide { left, shares, .. } = &prompt.body else {
        return bar;
    };
    let left = *left;
    let [edge, side] = input
        .profile
        .slots([SlotName::DivideEdge, SlotName::DivideSide]);
    let mut steppers = Vec::new();
    let controls = shares.iter().filter_map(|&share| {
        if let Some(edge) = edge {
            edge_share(share, left, input, (edge, side), &mut steppers)
        } else {
            share_control(share, left, input)
        }
    });
    bar.children(controls.flatten())
}

/// The control over a recipient that is an object: a column of the button that gives it one
/// more, its share, and the button that takes one away. The column sits just right of the
/// card's centre so that even on a narrow table there is room to press the card on its left.
/// On windows shorter than `size::SHORT_WINDOW_HEIGHT`, cards narrow enough that the default
/// offset leaves too little room on the left for a press target, so shift the column closer
/// to the card's right edge without moving taller windows.
fn share_control(share: Share, left: u8, input: &HudIn) -> Option<Vec<Element>> {
    let Subject::Object { slot } = share.on else {
        return None;
    };
    let (more, less) = steps(share, left, size::SHARE_STEP, input.words);
    let mut control = column()
        .name(&format!("share {}", slot.0))
        .align_items(Align::Center)
        .gap(space::S)
        .child(more)
        .child(amount(share.amount))
        .child(less);
    let anchor_x = if input.window.size.height < size::SHORT_WINDOW_HEIGHT {
        ratio::DIVIDE_SHARE_SHORT_ANCHOR_X
    } else {
        ratio::DIVIDE_SHARE_ANCHOR_X
    };
    control.anchor = Some(Anchor::Object(
        anchor_target(share.on),
        Vec2::new(anchor_x, 0.5),
    ));
    Some(vec![control])
}

/// The phone's control for a recipient that is an object. A card on the phone's table can be
/// as small as 56 by 76 points, too small to hold buttons of the phone's touch size
/// (`checks.target_points` in the phone profile) and still leave a part of itself that size free to press. So
/// the column of the button that gives one more over the one that takes one away, at an icon
/// button's full size, stands against the card's edge outside it, and the share stands on the
/// card just inside that edge, on a strip low enough to leave the rest of the card free. Both
/// go above a card the opponent controls, at the top of the phone's table, and below one the
/// viewer controls, towards the window's foot, so that neither stands over the middle of the
/// table, where the prompt bar is.
fn edge_share(
    share: Share,
    left: u8,
    input: &HudIn,
    (safe, side): (Slot, Option<Slot>),
    steppers: &mut Vec<Rect>,
) -> Option<Vec<Element>> {
    let Subject::Object { slot } = share.on else {
        return None;
    };
    let theirs = opponent_controls(input, slot);
    let target = input.profile.data().checks.target_points;
    let (more, less) = steps(share, left, target, input.words);
    let name = format!("share {}", slot.0);
    // The share's strip, as high as a desktop step is wide, but short enough that the rest of the
    // card, which the strip stands on, is still a touch target high (the "reachable" check).
    // A card 66 points high would otherwise keep 38.
    let high = input
        .placement_scene
        .and_then(|layout| layout.bounds(ElementId(u32::from(slot.0))))
        .map_or(size::SHARE_STEP, |card| {
            size::SHARE_STEP.min((card.height - target - 1.0).max(space::M))
        });
    let mut shown = text(&share.amount.to_string())
        .name(&format!("share amount {}", slot.0))
        .style(type_style::BODY)
        .text_align(TextAlign::Center)
        .background(color::PANEL)
        .radius(space::S)
        .height(high)
        .min_width(high);
    // Beside the card, the share stands between its steppers, outside the card, so it takes a
    // stepper's size whatever the card's height leaves for a strip on it.
    if let Some(bounds) =
        side.and_then(|side| beside(input, slot, side, (target, target), steppers))
    {
        steppers.push(bounds);
        let mut control = row()
            .name(&name)
            .gap(space::S)
            .align_items(Align::Center)
            .child(more)
            .child(shown.height(target).min_width(target).width(target))
            .child(less);
        control.anchor = Some(Anchor::Point(Vec2::new(bounds.x, bounds.y), Vec2::ZERO));
        return Some(vec![control]);
    }
    // A card too short for a strip that leaves a touch target free above it, as on the
    // landscape phone or at an enlarged font scale, holds no share: the steppers then stand in
    // a row, with the share between them at a stepper's size.
    let line = type_style::BODY.size * type_style::BODY.line_height * input.font_scale;
    let in_row = high < line;
    let (mut control, control_size) = if in_row {
        let share = shown.clone().height(target).min_width(target).width(target);
        (
            row()
                .name(&name)
                .gap(space::S)
                .align_items(Align::Center)
                .child(more)
                .child(share)
                .child(less),
            Vec2::new(target + 2.0 * (target + space::S), target),
        )
    } else {
        (
            column().name(&name).gap(space::S).child(more).child(less),
            Vec2::new(target, 2.0 * target + space::S),
        )
    };
    let (beside, above) = edge_stepper(input, slot, safe.rect, control_size, theirs, steppers)
        .unwrap_or((None, theirs));
    (control.anchor, shown.anchor) = if above {
        (
            Some(Anchor::Above(anchor_target(share.on), 0.0)),
            Some(Anchor::Above(anchor_target(share.on), -high)),
        )
    } else {
        (
            Some(Anchor::Below(anchor_target(share.on), 0.0)),
            Some(Anchor::Below(anchor_target(share.on), -high)),
        )
    };
    if let Some(bounds) = beside {
        control.anchor = Some(Anchor::Point(Vec2::new(bounds.x, bounds.y), Vec2::ZERO));
    }
    Some(if in_row {
        vec![control]
    } else {
        vec![control, shown]
    })
}

/// Tries the card's ends first, then a position beside it when the rows or the life orb
/// block those ends. A side placement supplies a screen box. The share stays on the card.
fn edge_stepper(
    input: &HudIn,
    slot: ObjectId,
    safe: Rect,
    control_size: Vec2,
    theirs: bool,
    steppers: &mut Vec<Rect>,
) -> Option<(Option<Rect>, bool)> {
    let layout = input.placement_scene?;
    let card = layout.bounds(ElementId(u32::from(slot.0)))?;
    let (width, height) = (control_size.x, control_size.y);
    let x = card.x + (card.width - width) / 2.0;
    let above = rect(x, card.y - height, width, height);
    let below = rect(x, card.y + card.height, width, height);
    let vertical = if theirs {
        [above, below]
    } else {
        [below, above]
    };
    let side_top = if theirs {
        card.y
    } else {
        card.y + card.height - height
    };
    let beside = [card.x + card.width + space::S, card.x - width - space::S]
        .map(|x| rect(x, side_top, width, height));

    let overlap = input
        .profile
        .data()
        .hud
        .floating_prompt
        .map_or(0.0, |metrics| metrics.overlap);
    let candidates: Vec<_> = vertical
        .into_iter()
        .chain(beside)
        .enumerate()
        .filter(|&(_, bounds)| {
            contains(safe, bounds)
                && steppers
                    .iter()
                    .all(|&placed| intersection(placed, bounds).is_none())
        })
        .collect();
    let boxes = || candidates.iter().map(|&(_, bounds)| inset(bounds, overlap));
    let (selected, placed) = layout
        .place("divide stepper", occupied(true), boxes())
        .or_else(|| layout.place("divide stepper", occupied(false), boxes()))?;
    steppers.push(placed);
    if candidates[selected].0 < vertical.len() {
        Some((None, placed.y < card.y))
    } else {
        Some((Some(placed), theirs))
    }
}

/// The slot reserves room for a full-size stepper alongside a recipient.
fn beside(
    input: &HudIn,
    object: ObjectId,
    safe: Slot,
    (target, label): (f32, f32),
    steppers: &[Rect],
) -> Option<Rect> {
    let layout = input.placement_scene?;
    let card = layout.bounds(ElementId(u32::from(object.0)))?;
    let width = 2.0 * (target + space::S) + label;
    let centre = card.y + (card.height - target) / 2.0;
    let tops = [centre, card.y, card.y + card.height - target];
    let candidates = [card.x + card.width + space::S, card.x - width - space::S]
        .into_iter()
        .flat_map(|x| tops.map(|top| rect(x, top, width, target)))
        .filter(|&bounds| {
            contains(safe.rect, bounds)
                && steppers
                    .iter()
                    .all(|&placed| intersection(placed, bounds).is_none())
        })
        .map(Into::into)
        .collect::<Vec<kit_scene::Candidate>>();
    let (_, bounds) = layout
        .place("divide stepper", occupied(true), candidates.clone())
        .or_else(|| layout.place("divide stepper", occupied(false), candidates))?;
    Some(bounds)
}

/// What a division's steppers keep clear of: the cards, the phase icon, the viewer's life orb,
/// the prompt's stacked buttons and, with `pill`, the prompt's pill. A stepper is tried clear of the pill first, and only
/// where no place is, over it: a button drawn over the pill's words leaves them readable
/// around it, where one over the viewer's life total would hide it.
fn occupied(pill: bool) -> Vec<kit_scene::NodeQuery> {
    let mut queries = vec![
        Group::YourRows.children(),
        Group::TheirRows.children(),
        Group::Stack.children(),
        PlacementScene::phase_query(),
        PlacementScene::viewer_controls_query(),
        PlacementScene::prompt_stack_query(),
    ];
    if pill {
        queries.push(PlacementScene::prompt_pill_query());
    }
    queries
}

/// The buttons `side` points across that give the share one more and take one away, each
/// sending the session `Click::Number` with the share it asks for. One more cannot be given
/// when nothing is left, nor one taken from nothing, as the web's `Shares` disables them.
fn steps(Share { on, amount }: Share, left: u8, side: f32, words: &Words) -> (Element, Element) {
    let step = |icon, name: &str, to: Option<u8>| {
        let button = icon_button(icon, name)
            .width(side)
            .height(side)
            .radius(side / 2.0)
            .enabled(to.is_some());
        match to {
            Some(n) => button.on_press(Divide::message(Click::Number {
                n: u64::from(n),
                on: Some(on),
            })),
            None => button,
        }
    };
    (
        step(
            icons::PLUS,
            &words.format(&Msg::hud_control_more()),
            (left > 0).then(|| amount.saturating_add(1)),
        ),
        step(
            icons::MINUS,
            &words.format(&Msg::hud_control_less()),
            amount.checked_sub(1),
        ),
    )
}

/// A recipient's share, on a panel.
fn amount(amount: u8) -> Element {
    text(&amount.to_string())
        .style(type_style::TITLE)
        .text_align(TextAlign::Center)
        .background(color::PANEL)
        .radius(space::S)
        .padding(space::S)
        .min_width(size::SHARE_STEP)
}

fn opponent_controls(input: &HudIn<'_>, slot: beryl_protocol::protocol::ObjectId) -> bool {
    (input.view)
        .and_then(|view| view.objects.iter().find(|object| object.slot == slot))
        .is_some_and(|object| object.controller == Side::Opponent)
}

pub(super) fn details(input: &HudIn<'_>) -> Details {
    let shares = match input.prompt.map(|prompt| &prompt.body) {
        Some(ShapeBody::Divide { shares, .. }) => shares.as_slice(),
        _ => &[],
    };
    Details::Divide(
        shares
            .iter()
            .map(|share| match share.on {
                Subject::Object { slot } => opponent_controls(input, slot),
                _ => false,
            })
            .collect(),
    )
}
