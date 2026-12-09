//! The cards of a player's graveyard that player may cast or play from there, and the cards of
//! exile the viewer may cast, which the table shows at the end of their hand row rather than on
//! their pile, as MTG Arena does for both seats.

use vellum_protocol::protocol::{ObjectView, Side, ZoneName};

use super::{Zones, side_index};

/// Whether `object` has a graveyard permission for its owner or an exile casting permission for
/// the viewer, including one that starts on a later turn. The table shows these known cards at
/// the end of the hand row until they are cast or their permission expires.
pub fn in_hand_fan(object: &ObjectView) -> bool {
    (object.castable_from_graveyard && object.zone == ZoneName::Graveyard)
        || ((object.castable_from_exile || object.castable_from_exile_later)
            && object.zone == ZoneName::Exile
            && object.name.is_some())
}

/// The cards of `side`'s graveyard (or the shared graveyard when `side` is `None`), in the
/// pile's order, split into those the pile shows and those `side`'s hand row shows
/// (`in_hand_fan`). A shared graveyard's playable cards go to the viewer's hand.
pub(super) fn graveyard_pile<'a>(
    zones: &Zones<'a>,
    side: Option<Side>,
) -> (Vec<&'a ObjectView>, Vec<&'a ObjectView>) {
    let cards = zones.listed(side.map_or(zones.shared_piles[1], |s| zones.piles[side_index(s)][1]));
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
