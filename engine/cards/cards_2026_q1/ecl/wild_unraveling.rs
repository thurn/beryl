// Generated from the card store by `just card header`: notes go below the end marker.
//! Wild Unraveling {U}{U}
//! Instant
//!
//! As an additional cost to cast this spell, blight 2 or pay {1}. (To blight 2, put two -1/-1
//! counters on a creature you control.)
//! Counter target spell.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WildUnraveling
    .additional_cost(&[CostPart::OneOf(&[
        Cost::blight(2),
        Cost::mana(ManaCost::generic(1)),
    ])])
    .abilities(&[Ability::spell()
        .target(&TargetSpec::spell())
        .effect(&counter(target()))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const WILD: &str = Card::WildUnraveling;

    /// The opponent casts the cheap artifact for Wild Unraveling to counter.
    const OPPONENT_CASTS: Action = THEM.casts(Prop::Artifact);

    pub const SCENARIOS: &[Scenario] = &[
        // Both -1/-1 counters go on the one creature chosen; the 3/3 survives as a 1/1.
        Scenario::new("Wild Unraveling blights one creature with both counters")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(
                P0,
                &[
                    Prop::GreenWhiteCreature,
                    Prop::Vanilla,
                    Card::Island,
                    Card::Island,
                ],
            )
            .hand(P0, &[WILD])
            .battlefield(P1, &[Card::Plains])
            .hand(P1, &[Prop::Artifact, Card::Plains])
            .actions(&[
                OPPONENT_CASTS,
                ME.casts(WILD),
                ME.picks(Prop::GreenWhiteCreature),
                ME.counters(Prop::GreenWhiteCreature, CounterKind::MinusOne, 2),
                ME.pt(Prop::GreenWhiteCreature, 1, 1),
                ME.counters(Prop::Vanilla, CounterKind::MinusOne, 0),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
            ]),
        // The counters need not leave the creature alive: the 2/1 dies, and the spell is
        // still countered.
        Scenario::new("Wild Unraveling may blight a creature the counters kill")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Prop::Vanilla, Card::Island, Card::Island])
            .hand(P0, &[WILD])
            .battlefield(P1, &[Card::Plains])
            .hand(P1, &[Prop::Artifact, Card::Plains])
            .actions(&[
                OPPONENT_CASTS,
                ME.casts(WILD),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
            ]),
        // Three +1/+1 counters and two -1/-1 counters leave one +1/+1 counter.
        Scenario::new("Wild Unraveling's -1/-1 counters cancel +1/+1 counters")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Island, Card::Island])
            .permanents(
                P0,
                &[Permanent::new(Prop::Vanilla).counters(CounterKind::PlusOne, 3)],
            )
            .hand(P0, &[WILD])
            .battlefield(P1, &[Card::Plains])
            .hand(P1, &[Prop::Artifact, Card::Plains])
            .actions(&[
                OPPONENT_CASTS,
                ME.casts(WILD),
                ME.counters(Prop::Vanilla, CounterKind::PlusOne, 1),
                ME.counters(Prop::Vanilla, CounterKind::MinusOne, 0),
                ME.pt(Prop::Vanilla, 3, 2),
            ]),
        // With no creature to blight, the extra {1} is the only way to pay.
        Scenario::new("Wild Unraveling costs {1} more without a creature to blight")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Island, Card::Island, Card::Island])
            .hand(P0, &[WILD])
            .battlefield(P1, &[Card::Plains])
            .hand(P1, &[Prop::Artifact, Card::Plains])
            .actions(&[
                OPPONENT_CASTS,
                ME.casts(WILD),
                ME.tapped(Card::Island, 3),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
            ]),
        // With a creature and the mana both, the caster chooses: here the {1}.
        Scenario::new("Wild Unraveling's caster may pay {1} rather than blight")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(
                P0,
                &[
                    Prop::GreenWhiteCreature,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .hand(P0, &[WILD])
            .battlefield(P1, &[Card::Plains])
            .hand(P1, &[Prop::Artifact, Card::Plains])
            .actions(&[
                OPPONENT_CASTS,
                ME.casts(WILD),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                ME.tapped(Card::Island, 3),
                ME.counters(Prop::GreenWhiteCreature, CounterKind::MinusOne, 0),
            ]),
    ];
}
