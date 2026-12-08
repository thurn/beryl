// Generated from the card store by `just card header`: notes go below the end marker.
//! Lavinia, Azorius Renegade {W}{U}
//! Legendary Creature — Human Soldier, 2/2
//!
//! Each opponent can't cast noncreature spells with mana value greater than the number of lands
//! that player controls.
//! Whenever an opponent casts a spell, if no mana was spent to cast it, counter that spell.
// End of the generated card header.

use crate::prelude::*;

const LANDS_CASTING_PLAYER_CONTROLS: Amount = Amount::Count(&Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::All(&[land(), Filter::Whose(&Players::ThatPlayer)]),
});

pub static CARD: CardDef = Printed::LaviniaAzoriusRenegade
    .abilities(&[
        Ability::rule_change(&RuleChange {
            players: Players::EachOpponent,
            what: Governed::CastSpells(Filter::All(&[
                Filter::Not(&Filter::Types(Types::CREATURE)),
                Filter::ManaValueGreaterThan(&LANDS_CASTING_PLAYER_CONTROLS),
            ])),
            when: When::Never,
        }),
        Ability::triggered(&Trigger::casts(Players::EachOpponent, Filter::Any))
            .only_if(&Condition::Compare(
                Amount::ManaSpent(Objects::TriggeredOn),
                Comparison::Equal,
                Amount::Fixed(0),
            ))
            .effect(&counter(Objects::TriggeredOn)),
    ])
    .card();
