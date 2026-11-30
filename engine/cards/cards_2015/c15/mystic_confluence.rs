// Generated from the card store by `just card header`: notes go below the end marker.
//! Mystic Confluence {3}{U}{U}
//! Instant
//!
//! Choose three. You may choose the same mode more than once.
//! • Counter target spell unless its controller pays {3}.
//! • Return target creature to its owner's hand.
//! • Draw a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MysticConfluence
    .abilities(&[Ability::modal(&Modal {
        choose: 3,
        repeat: true,
        modes: &[
            Mode {
                effect: &unless_its_controller_pays(&counter(target()), ManaCost::generic(3)),
                targets: &[TargetSpec::spell()],
            },
            Mode {
                effect: &return_to_hand(target()),
                targets: &[TargetSpec::creature()],
            },
            Mode {
                effect: &draw(you(), 1),
                targets: &[],
            },
        ],
    })])
    .card();
