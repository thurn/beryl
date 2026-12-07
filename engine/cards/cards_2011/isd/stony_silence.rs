// Generated from the card store by `just card header`: notes go below the end marker.
//! Stony Silence {1}{W}
//! Enchantment
//!
//! Activated abilities of artifacts can't be activated.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::StonySilence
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

    const STONY: &str = Card::StonySilence;
    const CRYPT: &str = Card::ManaCrypt;
    const LED: &str = Card::LionsEyeDiamond;
    const GREAVES: &str = Card::LightningGreaves;

    /// P0 controls Stony Silence and `others`, and holds an Island to play and an Equipment
    /// that costs {1}. The Island keeps P0's priority a decision once nothing else can be
    /// done: a player who could only pass isn't asked.
    const fn silence(name: &'static str, others: &'static [&'static str]) -> Scenario {
        Scenario::new(name)
            .battlefield(P0, others)
            .hand(P0, &[Card::Island, Prop::Equipment])
    }

    pub const SCENARIOS: &[Scenario] = &[
        // The second ruling: mana abilities are stopped too. Mana Crypt alone could pay for the
        // Equipment, which P0 can't cast: P0 may pass or play the Island, and no more.
        silence(
            "an artifact's mana ability can't be activated",
            &[STONY, CRYPT],
        )
        .interaction(&[CRYPT])
        .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
        // A land's mana ability is no artifact's: the Plains pays for the Equipment.
        silence(
            "a land's mana ability can still be activated",
            &[STONY, CRYPT, Card::Plains],
        )
        .interaction(&[CRYPT])
        .actions(&[
            ME.casts(Prop::Equipment),
            ME.tapped(Card::Plains, 1),
            ME.tapped(CRYPT, 0),
            Resolve,
            ME.controls(Prop::Equipment, 1),
        ]),
        // Lion's Eye Diamond's mana ability, activated only as an instant, is not offered, and
        // P1's Stony Silence stops P0's artifacts as well as P1's own.
        silence("an instant-speed mana ability can't be activated", &[LED])
            .interaction(&[LED])
            .battlefield(P1, &[STONY])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
        // Equip is an activated ability of the Equipment (see CR 702.6a), and is stopped.
        silence("equip can't be activated", &[STONY, GREAVES, Prop::Vanilla])
            .interaction(&[GREAVES])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
        // The restriction lasts only while Stony Silence is on the battlefield. P0 casts it,
        // and on P1's turn Portable Hole exiles it, and P0 can activate Lion's Eye Diamond
        // again.
        Scenario::new("Stony Silence leaving the battlefield ends its restriction")
            .interaction(&[LED])
            .battlefield(P0, &[Card::Plains, Card::Plains, LED])
            .hand(P0, &[STONY, Card::Island])
            .battlefield(P1, &[Card::Plains])
            .hand(P1, &[Card::PortableHole])
            .library(P0, &[Card::Island, Card::Island])
            .library(P1, &[Card::Island, Card::Island])
            .actions(&[
                ME.casts(STONY),
                Resolve,
                ME.deciding(DecisionKind::Priority, 2),
                ME.passes(),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.casts(Card::PortableHole),
                Resolve,
                THEM.targets(STONY),
                Resolve,
                ME.controls(STONY, 0),
                THEM.passes(),
                ME.activates(LED, 0),
                ME.chooses_color(Colors::RED),
                ME.mana(ManaColor::Red, 3),
            ]),
    ];
}
