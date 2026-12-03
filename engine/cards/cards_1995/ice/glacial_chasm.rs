// Generated from the card store by `just card header`: notes go below the end marker.
//! Glacial Chasm
//! Land
//!
//! Cumulative upkeep—Pay 2 life. (At the beginning of your upkeep, put an age counter on this
//! permanent, then sacrifice it unless you pay its upkeep cost for each age counter on it.)
//! When this land enters, sacrifice a land.
//! Creatures you control can't attack.
//! Prevent all damage that would be dealt to you.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::GlacialChasm
    .abilities(&[
        Ability::cumulative_upkeep(Cost::of_parts(&[CostPart::Life(2)])),
        when_enters(&sacrifice_chosen(
            Players::You,
            Filter::Types(Types::LAND),
            1,
        )),
        Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::Attack {
                attackers: permanents(creature_you_control()),
                unless_defender_controls: None,
            },
            when: When::Never,
        }),
        Ability::replacing(&Replacement::prevents_damage_to(Players::You)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
