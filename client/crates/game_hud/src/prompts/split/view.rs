//! The prompt shape `Split`: cards dealt out between two piles, such as a scry's top and bottom
//! of the library. The two piles are held up in the tray (`table::tray_layout`) as two boxes
//! side by side, each under the session's name for it, as the web interface's `TrayUnder`
//! (`ui/src/stage/Tray.tsx`) draws them. A click on a card sends it to the other pile, and a
//! card carried into a box is dropped there before the card it was let go in front of
//! (`Client::drop_held`). Which cards may move, and where each lies after a click, is the
//! session's: its reply is drawn.
//!
//! Cards picked out of the library from among the rest lie in one fan with no boxes, the picked
//! ones marked by the prompt. Cards put back from the hand onto the library lie as the library
//! and the hand, and their piles' boxes are drawn with their names and no edges, as the web's
//! `TrayPiles` draws them; the table draws the library's card backs under the cards on it.
//!
//! Cards ordered on the library in one pile, Arena's "Order Cards" ("Drag cards to order them on
//! top of your library.", `Qrd11-wXZrk 8:04.0`), lie in one box with no name over it, the
//! bottom card at the left and the top card at the right, as the session lists them. The
//! session's words for the row's ends, "Bottom" and "Top" (`words.piles`), are written under
//! the box's left and right ends, as Arena writes them.
//!
//! A scry's cards, Arena's scry screen (`SN9QFe2kM4Y 29:18.5`), lie in one row in one box with
//! the library's card back among them (`TrayKind::Scry`): the cards left of it go to the
//! bottom and those right of it stay on top, the rightmost on top of all. The box has no name
//! over it, and the piles' names, "BOTTOM" and "TOP", are written under its left and right
//! ends.
//!
//! The flat layer is drawn over the table, so a box is its rim and its name alone, and lets the
//! pointer through to the cards in it: the web's translucent fill would cover them.

use crate::prompts::{Piles, tray};
use glam::Vec2;
use vellum_protocol::prompt::{PromptView, ShapeBody};

use crate::hud::HudIn;
use game_table::table::tray_boxes;
use kit_base::geometry::Rect;
use kit_base::tokens::{color, size, type_style};
use kit_text::text::TypeStyle;
use kit_ui::element::{Anchor, Element, TextAlign, row, text};

/// The type of the pile names and of the words for a row's ends.
fn label(input: &HudIn) -> TypeStyle {
    let space = input.profile.tray();
    let per_point = space.stage_height / input.window.size.height;
    TypeStyle {
        weight: 600,
        // `.stage-tray-label`'s `max(12px, calc(var(--heading) * 0.5))`.
        size: ((space.heading * 0.5).max(size::SPLIT_LABEL_LEAST) / per_point)
            .max(input.profile.data().checks.text_points.unwrap_or(0.0)),
        line_height: 1.0,
        ..type_style::BODY
    }
}

/// The type of the words for a row's ends: Arena writes "BOTTOM" and "TOP" under its scry's
/// box about as tall as the tray's heading (`SN9QFe2kM4Y 29:18.5`), twice its piles' names.
fn ends_label(input: &HudIn) -> TypeStyle {
    let space = input.profile.tray();
    let per_point = space.stage_height / input.window.size.height;
    let label = label(input);
    TypeStyle {
        weight: 700,
        size: (space.heading / per_point).max(label.size),
        ..label
    }
}

/// Where the words for the ends of a row on the library stand, under its box, or none where
/// `prompt` neither orders a pile nor scries. The prompt's words stand clear of it.
pub(crate) fn ends_area(prompt: &PromptView, input: &HudIn) -> Option<Rect> {
    let held = Piles::of(prompt)?;
    if tray::ordered_cards(prompt).is_none() && !held.scry() {
        return None;
    }
    let space = input.profile.tray();
    let size = input.window.size;
    let per_point = space.stage_height / size.height;
    let area = *tray_boxes(&held.held(None), space, size).first()?;
    // Arena's words stand in from the box's ends by about two thirds of the heading's height.
    let inset = space.heading * 0.7 / per_point; // scene-literals: 0.7 heading at SN9QFe2kM4Y 29:18.5.
    Some(Rect {
        x: area.x + inset,
        y: area.y + area.height + space.gap / per_point,
        width: (area.width - 2.0 * inset).max(0.0),
        height: ends_label(input).size,
    })
}

/// What the flat layer shows for `prompt`: the prompt bar, and a box round each pile's place in
/// the tray, its name in the strip over its cards; none for a fan, and none of their edges for
/// a put-back. A pile ordered on the library has no name over it, and the words for its row's
/// ends under it.
pub(super) fn view(prompt: &PromptView, input: &HudIn, bar: Element) -> Element {
    let (ShapeBody::Split { piles }, Some(held)) = (&prompt.body, Piles::of(prompt)) else {
        return bar;
    };
    let space = input.profile.tray();
    let size = input.window.size;
    let per_point = space.stage_height / size.height;
    let heading = space.heading / per_point;
    let label = label(input);
    let ends_style = ends_label(input);
    let edged = !held.put_back();
    // The one pile left to order on the library (`Pile::cards`), or a scry's one row.
    let ordered = tray::ordered_cards(prompt).is_some() || held.scry();
    let boxes = tray_boxes(&held.held(None), space, size);
    let ends = ends_area(prompt, input).map(|area| {
        tray::ends(
            &prompt.words.piles,
            input.words,
            Vec2::new(area.x, area.y),
            area.width,
            ends_style,
        )
    });
    bar.children(
        held.pile_indices()
            .iter()
            .filter_map(|&index| piles.get(index))
            .zip(boxes)
            .map(|(pile, area)| {
                // A scry's one box holds both piles, and is named for the prompt.
                let pile_label = if held.scry() {
                    input.words.format(&prompt.title)
                } else {
                    input.words.format(&pile.label)
                };
                let mut pile_box = row()
                    .name(&pile_label)
                    .width(area.width)
                    .height(area.height)
                    .passes(true);
                if edged {
                    pile_box = (pile_box.border((color::TRAY_PILE_RIM, size::TRAY_PILE_BORDER)))
                        .radius(size::TRAY_PILE_RADIUS);
                }
                if !ordered {
                    pile_box = pile_box.child(
                        text(&pile_label)
                            .style(label)
                            .color(color::GOLD)
                            .text_align(TextAlign::Center)
                            .grow(1.0)
                            .height(heading),
                    );
                }
                pile_box.anchor = Some(Anchor::Point(Vec2::new(area.x, area.y), Vec2::ZERO));
                pile_box
            }),
    )
    .children(ends)
}
