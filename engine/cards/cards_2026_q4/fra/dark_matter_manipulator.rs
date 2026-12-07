// Generated from the card store by `just card header`: notes go below the end marker.
//! Dark Matter Manipulator {B}
//! Creature — Human Warlock, 1/2
//!
//! When this creature enters, mill three cards.
//! This creature gets +2/+0 for every seven cards in your graveyard.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DarkMatterManipulator
    .abilities(&[
        when_enters(&mill(you(), 3)),
        Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: None,
            modifications: &[Modification::ModifyPtBy(
                &Amount::Times(
                    2,
                    &Amount::DividedBy {
                        of: &Amount::Count(&graveyard_of(&you())),
                        by: 7,
                    },
                ),
                &Amount::Fixed(0),
            )],
        }),
    ])
    .card();
