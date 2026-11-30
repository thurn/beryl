//! What the game screen shows to look at cards closely: the inspector for one card, the viewer
//! of a pile's cards and the cards an effect revealed.

pub use crate::hud::{inspector, viewer};
pub use viewer::revealed;

/// What the viewer shows the cards of (`inspect::viewer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Viewed {
    /// `side`'s library, graveyard or exile, or the shared pile when `side` is `None`.
    Pile(
        Option<beryl_protocol::protocol::Side>,
        beryl_protocol::protocol::ZoneName,
    ),
    /// A permanent and the attachments that share its touch target.
    Attached(beryl_protocol::protocol::ObjectId),
    /// The faces of the Revealed Cards pile.
    Revealed,
    /// The permanents of `side`'s battlefield row `row`, which a crowded row on a layout that
    /// collapses it shows as one pile.
    Row {
        side: beryl_protocol::protocol::Side,
        row: beryl_protocol::protocol::RowName,
    },
}
