// Generated from the card store by `just card header`: notes go below the end marker.
//! Null Rod {2}
//! Artifact
//!
//! Activated abilities of artifacts can't be activated.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::NullRod
    .abilities(&[Ability::rule_change(&RuleChange {
        players: Players::EachPlayer,
        what: Governed::ActivateAbilities {
            sources: AbilitySources::Matching(Filter::Types(Types::ARTIFACT)),
            mana_abilities: true,
        },
        when: When::Never,
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ROD: &str = Card::NullRod;
    const CRYPT: &str = Card::ManaCrypt;
    const GREAVES: &str = Card::LightningGreaves;
    const CHALICE: &str = Card::ChaliceOfTheVoid;
    const HELM: &str = Card::HelmOfAwakening;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Null Rod stops artifact mana abilities and equip")
            .interaction(&[CRYPT, GREAVES])
            .battlefield(P0, &[CRYPT, GREAVES, Prop::Vanilla])
            .battlefield(P1, &[ROD])
            .hand(P0, &[Card::Island, Prop::Equipment])
            // Pass or play the Island. Mana Crypt cannot pay for the Equipment in hand.
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
        Scenario::new("Null Rod also stops its controller's artifacts")
            .interaction(&[CRYPT])
            .battlefield(P0, &[ROD, CRYPT])
            .hand(P0, &[Card::Island, Prop::Equipment])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
        Scenario::new("Chalice of the Void still triggers under Null Rod")
            .interaction(&[CHALICE])
            .battlefield(P0, &[ROD])
            .hand(P0, &[CHALICE, Prop::ColorlessCreature])
            .actions(&[
                ME.casts(CHALICE),
                Resolve,
                ME.counters(CHALICE, CounterKind::Charge, 0),
                ME.casts(Prop::ColorlessCreature),
                Resolve,
                ME.has(Zone::Graveyard, Prop::ColorlessCreature, 1),
            ]),
        Scenario::new("Helm of Awakening still reduces spell costs under Null Rod")
            .interaction(&[HELM])
            .battlefield(P0, &[ROD, HELM, Card::Island])
            .hand(P0, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Prop::Vanilla),
                ME.tapped(Card::Island, 1),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
            ]),
    ];
}
