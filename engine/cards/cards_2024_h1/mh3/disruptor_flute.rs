// Generated from the card store by `just card header`: notes go below the end marker.
//! Disruptor Flute {2}
//! Artifact
//!
//! Flash
//! As this artifact enters, choose a card name.
//! Spells with the chosen name cost {3} more to cast.
//! Activated abilities of sources with the chosen name can't be activated unless they're mana
//! abilities.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DisruptorFlute
    .keywords(Keywords::FLASH)
    .abilities(&[
        Ability::replacing(&Replacement::choose_as_enters(ChosenKind::CardName)),
        Ability::rule_change(&RuleChange::spell_costs(
            Players::EachPlayer,
            Filter::HasChosenName,
            SpellCost::More(3),
        )),
        Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::ActivateAbilities {
                sources: AbilitySources::Named(Named::Chosen),
                mana_abilities: false,
            },
            when: When::Never,
        }),
    ])
    .card();
