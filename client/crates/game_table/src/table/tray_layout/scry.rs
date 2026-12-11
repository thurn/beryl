//! A scry's cards (`TrayKind::Scry`): one row in one box, the library's card back among them.
//! Arena's scry screen (`SN9QFe2kM4Y 29:18.5`, `IHPV6yRaFlk 19:58.0`, `Q-Hlet3WXig 15:53.5`)
//! writes "BOTTOM" under the box's left end and "TOP" under its right end, and lays the cards
//! and a card back for the library in one overlapping fan. The cards left of the back go to
//! the bottom of the library and the cards right of it stay on top, so the row reads from the
//! library's bottom at the left to its top at the right: the rightmost card is the top card.
//!
//! The session lists each pile with the card nearest the library's top first, so the row is
//! the bottom pile reversed, the back, then the top pile reversed.

use vellum_protocol::protocol::ObjectId;

use kit_space::arrange::screen::ScreenFit;
use kit_ui::input::Rect;

use super::{Held, Laid, Spot, TraySpace};

/// The row's cards in the order the row shows them from left to right, `None` for the
/// library's card back.
pub(super) fn row(held: &Held) -> impl Iterator<Item = Option<ObjectId>> + '_ {
    let pile = |index: usize| held.piles.get(index).into_iter().flatten().rev().copied();
    (pile(0).map(Some))
        .chain(std::iter::once(None))
        .chain(pile(1).map(Some))
}

/// `held`'s two piles, the bottom and the top, laid out as one fan with the library's back
/// between them, in one box over the tray's whole space. A card further right is drawn in
/// front, as Arena draws the row, and so is the back over the bottom's cards.
pub(super) fn scry(held: &Held, space: &TraySpace, span: (f32, f32)) -> Laid {
    let order: Vec<Option<ObjectId>> = row(held).collect();
    let region = space.region(span);
    // Arena's cards stand lower in the box than its middle, their tops an eighth of the box's
    // height under its top and their bottoms a little past its bottom (`SN9QFe2kM4Y 29:18.5`).
    let row = Rect {
        y: region.y + region.height * 0.12, // scene-literals: 0.12 box height above Arena's row.
        height: region.height * 0.9,        // scene-literals: 0.9 box height Arena's row spans.
        ..region
    };
    // Arena's cards are as tall as the row: no narrower cap on a card's width than that.
    let fit = space.fit();
    let fit = ScreenFit {
        most: fit.most.max(row.height / fit.aspect),
        ..fit
    };
    let mut layout = fit.scrolling_fan(order.len(), row, space.tuning.scry.into());
    let place = |card: ObjectId| order.iter().position(|&at| at == Some(card)).unwrap_or(0);
    let spot = |index: usize| {
        let rect = layout.items[index].rect;
        Spot {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            turn: layout.items[index].turn,
            drawn: index,
        }
    };
    let cards: Vec<usize> = held
        .piles
        .iter()
        .flatten()
        .map(|&card| place(card))
        .collect();
    let back = order.iter().position(Option::is_none).unwrap_or(0);
    let mut laid = Laid::of(
        cards.iter().map(|&index| spot(index)).collect(),
        vec![region],
    );
    let at = spot(back);
    laid.library = Some(Rect {
        x: at.x,
        y: at.y,
        width: at.width,
        height: space.fit().size(at.width).y,
    });
    laid.library_spot = Some(at);
    laid.row = (layout.items.iter())
        .map(|item| item.rect.x + item.rect.width / 2.0)
        .collect();
    // The grid's items are the row's cards from left to right, the back left out; each card of
    // the piles is the item at its place in the row less the back, if the back lies before it.
    layout.items.remove(back);
    laid.items = (cards.iter())
        .map(|&index| if index > back { index - 1 } else { index })
        .collect();
    laid.grids.push(layout);
    laid
}

/// Where the card `carried`, let go at `x` in the row's stage pixels, lands: the pile, 0 for
/// the bottom and 1 for the top, and its place in the session's order for that pile (the card
/// nearest the library's top first), counted with `carried` still in it, as the session's drop
/// counts it. `middles` is the middle of each place in the row, from left to right.
pub(super) fn landing(held: &Held, middles: &[f32], x: f32, carried: ObjectId) -> (usize, usize) {
    // The row without the carried card: how many of its places lie left of the point, how
    // many lie left of the back, and how many cards lie right of it.
    let mut left = 0;
    let mut back = 0;
    let mut seen = 0;
    for (card, &middle) in row(held).zip(middles) {
        if card == Some(carried) {
            continue;
        }
        if card.is_none() {
            back = seen;
        }
        if middle < x {
            left += 1;
        }
        seen += 1;
    }
    let top = seen - back - 1;
    // Left of the back, the card goes to the bottom with `left` of its cards under it; right of
    // it, to the top with `left - back - 1` of its cards under it.
    let (pile, from_top) = if left <= back {
        (0, back - left)
    } else {
        (1, top - (left - back - 1))
    };
    // The session counts the place with the carried card still in its pile: past its own
    // place, a place lies one later.
    let at = match held.piles[pile].iter().position(|&card| card == carried) {
        Some(own) if from_top >= own => from_top + 1,
        _ => from_top,
    };
    (pile, at)
}
