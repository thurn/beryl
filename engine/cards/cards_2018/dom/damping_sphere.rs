// Generated from the card store by `just card header`: notes go below the end marker.
//! Damping Sphere {2}
//! Artifact
//!
//! If a land is tapped for two or more mana, it produces {C} instead of any other type and amount.
//! Each spell a player casts costs {1} more to cast for each other spell that player has cast this
//! turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DampingSphere
    .abilities(&[
        Ability::mana_change(&ManaChange::ReplaceIfAtLeast {
            tapped: Filter::Types(Types::LAND),
            min_amount: 2,
            replacement: ManaSet::one(ManaColor::Colorless),
        }),
        Ability::rule_change(&RuleChange::spell_costs(
            Players::EachPlayer,
            Filter::Any,
            SpellCost::MoreBy(&Amount::SpellsCast(Players::You)),
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("A sphere reduces Ancient Tomb's mana and leaves Island alone")
                .interaction(&[Card::AncientTomb])
                .battlefield(P0, &[Card::AncientTomb, Card::Island])
                .battlefield(P1, &[Card::DampingSphere])
                .actions(&[
                    ME.activates(Card::Island, 0),
                    ME.mana(ManaColor::Blue, 1),
                    ME.activates(Card::AncientTomb, 0),
                    ME.mana(ManaColor::Colorless, 1),
                    ME.mana(ManaColor::Blue, 1),
                    ME.life(18),
                ]),
        ];
}
