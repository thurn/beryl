// Generated from the card store by `just card header`: notes go below the end marker.
//! Dovin's Veto {W}{U}
//! Instant
//!
//! This spell can't be countered.
//! Counter target noncreature spell.
// End of the generated card header.

use crate::prelude::*;

static CANT_BE_COUNTERED: RuleChange = RuleChange {
    players: Players::EachPlayer,
    what: Governed::Counter(Objects::This),
    when: When::Never,
};

pub static CARD: CardDef = Printed::DovinsVeto
    .abilities(&[
        Ability::rule_change(&CANT_BE_COUNTERED),
        Ability::spell()
            .target(&TargetSpec::one(
                TargetKind::Spell,
                Filter::Not(&Filter::Types(Types::CREATURE)),
            ))
            .effect(&counter(target())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Dovin's Veto counters a spell through Counterspell")
            .battlefield(P0, &[Card::Plains, Card::Island])
            .hand(P0, &[Card::DovinsVeto])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P1, &[Card::Island, Card::Island, Card::Plains])
            .hand(P1, &[Prop::Artifact, Prop::Instant])
            .actions(&[
                THEM.casts(Prop::Artifact),
                THEM.passes(),
                ME.casts(Card::DovinsVeto),
                THEM.casts(Prop::Instant),
                THEM.targets(Card::DovinsVeto),
                ME.has(Zone::Graveyard, Card::DovinsVeto, 1),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
            ]),
        Scenario::new("Dovin's Veto leaves other spells counterable")
            .battlefield(P0, &[Card::Plains, Card::Island])
            .hand(P0, &[Card::DovinsVeto])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P1, &[Card::Island, Card::Island, Card::Plains])
            .hand(P1, &[Prop::Artifact, Prop::Instant])
            .actions(&[
                THEM.casts(Prop::Artifact),
                THEM.passes(),
                ME.casts(Card::DovinsVeto),
                THEM.casts(Prop::Instant),
                THEM.targets(Prop::Artifact),
                Resolve,
                stack(1),
                ME.has(Zone::Graveyard, Card::DovinsVeto, 1),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
            ]),
    ];
}
