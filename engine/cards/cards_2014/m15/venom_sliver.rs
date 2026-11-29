// Generated from the card store by `just card header`: notes go below the end marker.
//! Venom Sliver {1}{G}
//! Creature — Sliver, 1/1
//!
//! Sliver creatures you control have deathtouch. (Any amount of damage a creature with deathtouch
//! deals to a creature is enough to destroy it.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::VenomSliver
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: permanents(Filter::All(&[
            creature(),
            Filter::Subtype(Subtype::Sliver),
            yours(),
        ])),
        condition: None,
        modifications: &[Modification::AddKeywords(Keywords::DEATHTOUCH)],
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("An opponent's Sliver does not gain deathtouch")
                .interaction(&[Card::AcidicSliver, Card::MetallicSliver])
                .battlefield(P0, &[Card::VenomSliver, Card::AcidicSliver])
                .battlefield(P1, &[Card::MetallicSliver])
                .actions(&[
                    advance_to(1, TurnStep::BeginningOfCombat),
                    ME.passes(),
                    Action::choose(P0, DecisionKind::Attacker, Card::AcidicSliver),
                    ME.answers(DecisionKind::Attacker, Pick::Done),
                    Action::choose(P1, DecisionKind::Blocker, Card::MetallicSliver),
                    advance_to(1, TurnStep::EndOfCombat),
                    ME.controls(Card::AcidicSliver, 1),
                    THEM.has(Zone::Graveyard, Card::MetallicSliver, 1),
                ]),
        ];
}
