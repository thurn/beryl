// Generated from the card store by `just card header`: notes go below the end marker.
//! Miren, the Moaning Well
//! Legendary Land
//!
//! {T}: Add {C}.
//! {3}, {T}, Sacrifice a creature: You gain life equal to the sacrificed creature's toughness.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MirenTheMoaningWell
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless)),
        Ability::activated(Cost::of(
            mana("{3}"),
            &[
                CostPart::TAP,
                CostPart::sacrifice(Filter::Types(Types::CREATURE)),
            ],
        ))
        .effect(&Effect::GainLife {
            player: you(),
            amount: Amount::Toughness(Objects::Paid(CostAction::Sacrifice)),
        }),
    ])
    .card();
