//! Which record of a card gives the face the table draws it with.

use beryl_protocol::protocol::ObjectView;

use crate::faces::Faces;

/// The board-size layer of the face of the card `shown` records, if it has one. A card's
/// printing, or a token's, which tells apart tokens that share a name, is found first.
pub(in crate::table) fn face_of(faces: &Faces, shown: &ObjectView) -> Option<u16> {
    (shown.printing.and_then(|ix| faces.printing_layer(ix)))
        .or_else(|| {
            (shown.token_printing.as_deref()).and_then(|printing| faces.board_layer(printing))
        })
        .or_else(|| faces.board_layer(shown.name.as_deref().unwrap_or("")))
}

/// The card's record before the script, `earlier`, where its face is the one to draw: where
/// `shown`, the record the frame draws it from, names no face and `earlier` does.
///
/// A card the seat stops knowing during a script, such as one from its hand or graveyard
/// shuffled into a library, keeps the face it had while it waits for its step and while it
/// moves. Its pose turns it face down as it leaves, as Arena's does (UI Conventions, "Cards
/// put into a library together"). Drawn from the later record instead, a whole hand and
/// graveyard turned into card backs where they lay as soon as the script began.
pub(super) fn kept_face<'v>(
    shown: &ObjectView,
    earlier: Option<&'v ObjectView>,
) -> Option<&'v ObjectView> {
    earlier.filter(|earlier| shown.name.is_none() && earlier.name.is_some())
}

#[cfg(test)]
mod tests {
    use beryl_protocol::protocol::{ObjectId, ObjectView, Side, ZoneName};

    use super::kept_face;

    fn record(zone: ZoneName, owner: Side, name: Option<&str>) -> ObjectView {
        let slot = ObjectId(1);
        name.map_or_else(
            || ObjectView::hidden(slot, zone, owner, owner),
            |name| ObjectView::card(slot, name, zone, owner, owner),
        )
    }

    /// Your Island shuffled into the library keeps its face until it leaves; the opponent's
    /// hand card, which you never saw, stays a back; and a card you come to know shows its
    /// new face.
    #[test]
    fn a_card_keeps_the_face_the_seat_saw_until_its_pose_turns_it_over() {
        let island = record(ZoneName::Hand, Side::You, Some("Island"));
        let shuffled = record(ZoneName::Library, Side::You, None);
        assert_eq!(kept_face(&shuffled, Some(&island)), Some(&island));

        let theirs = record(ZoneName::Hand, Side::Opponent, None);
        let in_library = record(ZoneName::Library, Side::Opponent, None);
        assert_eq!(kept_face(&in_library, Some(&theirs)), None);

        let drawn = record(ZoneName::Hand, Side::You, Some("Opt"));
        let unknown = record(ZoneName::Library, Side::You, None);
        assert_eq!(kept_face(&drawn, Some(&unknown)), None);
        assert_eq!(kept_face(&shuffled, None), None);
    }
}
