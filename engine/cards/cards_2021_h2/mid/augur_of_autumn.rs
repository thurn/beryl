// Generated from the card store by `just card header`: notes go below the end marker.
//! Augur of Autumn {1}{G}{G}
//! Creature — Human Druid, 2/3
//!
//! You may look at the top card of your library any time.
//! You may play lands from the top of your library.
//! Coven — As long as you control three or more creatures with different powers, you may cast
//! creature spells from the top of your library.
// End of the generated card header.

use crate::prelude::*;

const CREATURES_YOU_CONTROL: Objects = permanents(Filter::All(&[creature(), yours()]));

pub static CARD: CardDef = Printed::AugurOfAutumn
    .abilities(&[
        Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::Player(PlayerRules::LOOK_AT_TOP_OF_LIBRARY),
            when: When::AsUsual,
        }),
        Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::PlayLandsFrom(Zone::Library),
            when: When::AsUsual,
        }),
        Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::CastFromLibraryTop(creature()),
            when: When::AsUsual,
        })
        .only_if(&Condition::Compare(
            Amount::DifferentPowers(&CREATURES_YOU_CONTROL),
            Comparison::AtLeast,
            Amount::Fixed(3),
        ))
        .coven(),
    ])
    .card();
