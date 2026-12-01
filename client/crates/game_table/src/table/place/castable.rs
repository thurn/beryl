//! The cards of the viewer's graveyard or exile that the viewer may cast from there, which the
//! table shows at the end of the viewer's hand rather than on their pile.

use beryl_protocol::protocol::{ObjectView, Side, ZoneName};

use super::{Zones, side_index};

/// Whether `object` is a graveyard or exile card that the viewer may cast from there
/// (`ObjectView::castable_from_graveyard` or `ObjectView::castable_from_exile`), which the table
/// shows at the end of the viewer's hand, as MTG Arena shows flashback and Ragavan's exiled cards,
/// until it is cast or may no longer be.
pub fn in_hand_fan(object: &ObjectView) -> bool {
    (object.castable_from_graveyard && object.zone == ZoneName::Graveyard)
        || (object.castable_from_exile && object.zone == ZoneName::Exile && object.name.is_some())
}

/// The cards of `side`'s graveyard (or the shared graveyard when `side` is `None`), in the
/// pile's order, split into those the pile shows and those the hand shows (`in_hand_fan`).
pub(super) fn graveyard_pile<'a>(
    zones: &Zones<'a>,
    side: Option<Side>,
) -> (Vec<&'a ObjectView>, Vec<&'a ObjectView>) {
    let cards = zones.listed(side.map_or(zones.shared_piles[1], |s| zones.piles[side_index(s)][1]));
    if side == Some(Side::Opponent) {
        return (cards, Vec::new());
    }
    cards.into_iter().partition(|object| !in_hand_fan(object))
}

/// Known exile cards the viewer may cast that are not tucked under a host, in arrival order.
pub(super) fn exile_fan<'a>(zones: &Zones<'a>) -> Vec<&'a ObjectView> {
    let mut cards: Vec<&'a ObjectView> = zones
        .objects()
        .filter(|o| o.zone == ZoneName::Exile && in_hand_fan(o) && zones.host(o).is_none())
        .collect();
    zones.in_arrival_order(&mut cards);
    cards
}
