// Generated from the card store by `just card header`: notes go below the end marker.
//! Otawara, Soaring City
//! Legendary Land
//!
//! {T}: Add {U}.
//! Channel — {3}{U}, Discard this card: Return target artifact, creature, enchantment, or
//! planeswalker to its owner's hand. This ability costs {1} less to activate for each legendary
//! creature you control.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::OtawaraSoaringCity
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Blue)),
        Ability::channel(mana("{3}{U}"))
            .target(&TargetSpec::permanent(Filter::Types(
                Types::ARTIFACT
                    .union(Types::CREATURE)
                    .union(Types::ENCHANTMENT)
                    .union(Types::PLANESWALKER),
            )))
            .effect(&return_to_hand(target()))
            .costs_less_by(&Amount::Count(&Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::All(&[
                    creature(),
                    Filter::Supertypes(Supertypes::LEGENDARY),
                    Filter::Whose(&Players::You),
                ]),
            })),
    ])
    .card();
