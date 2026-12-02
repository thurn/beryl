// Generated from the card store by `just card header`: notes go below the end marker.
//! Mutavault
//! Land
//!
//! {T}: Add {C}.
//! {1}: This land becomes a 2/2 creature with all creature types until end of turn. It's still a
//! land.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Mutavault
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless)),
        Ability::activated(Cost::mana(ManaCost::generic(1))).effect(&modify(
            this(),
            &[
                Modification::AddTypes(Types::CREATURE),
                Modification::SetBasePt(&Amount::Fixed(2), &Amount::Fixed(2)),
                Modification::AddEveryCreatureType,
            ],
            Duration::EndOfTurn,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const VAULT: &str = Card::Mutavault;

    pub const SCENARIOS: &[Scenario] = &[
        // The land is a 2/2 creature of every type until end of turn and still a land, so it
        // attacks. On the opponent's turn it is no longer a creature.
        Scenario::new("Mutavault animated attacks and is a land again next turn")
            .battlefield(P0, &[VAULT, Card::Forest])
            .actions(&[
                ME.creature(VAULT, false),
                ME.activates(VAULT, 1),
                Resolve,
                ME.tapped(Card::Forest, 1),
                ME.creature(VAULT, true),
                ME.pt(VAULT, 2, 2),
                ME.has_subtype(VAULT, Subtype::Dryad, true),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(VAULT),
                advance_to(1, TurnStep::CombatDamage),
                THEM.life(18),
                advance_to(2, TurnStep::PrecombatMain),
                ME.creature(VAULT, false),
                ME.controls(VAULT, 1),
            ]),
    ];
}
