// Generated from the card store by `just card header`: notes go below the end marker.
//! It That Heralds the End {1}{C}
//! Creature — Eldrazi Drone, 2/2
//!
//! Colorless spells you cast with mana value 7 or greater cost {1} less to cast.
//! Other colorless creatures you control get +1/+1.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ItThatHeraldsTheEnd
    .abilities(&[
        Ability::rule_change(&RuleChange::spell_costs(
            Players::You,
            Filter::All(&[Filter::Colorless, Filter::Not(&Filter::ManaValueAtMost(6))]),
            SpellCost::Less(1),
        )),
        Ability::static_ability(&LayerSpec {
            affected: Objects::Other(&permanents(Filter::All(&[
                Filter::Colorless,
                creature_you_control(),
            ]))),
            condition: None,
            modifications: &[Modification::ModifyPt(1, 1)],
        }),
    ])
    .card();
