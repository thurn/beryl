// Generated from the card store by `just card header`: notes go below the end marker.
//! Ephemerate {W}
//! Instant
//!
//! Exile target creature you control, then return it to the battlefield under its owner's control.
//! Rebound (If you cast this spell from your hand, exile it as it resolves. At the beginning of
//! your next upkeep, you may cast this card from exile without paying its mana cost.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Ephemerate
    .abilities(&[
        Ability::spell()
            .target(&TargetSpec::permanent(creature_you_control()))
            .effect(&sequence(&[
                exile(target()),
                put_onto_battlefield(&PutOnto {
                    objects: those(),
                    under: None,
                    tapped: false,
                    linked: false,
                    attacking: None,
                    counters: None,
                }),
            ])),
        Ability::rebound(),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const EPHEMERATE: &str = Card::Ephemerate;
    const WITNESS: &str = Card::TimelessWitness;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new(
            "A flickered unearthed creature is a new object and is not exiled at end of turn",
        )
        .interaction(&[Card::ScrapworkMutt])
        .battlefield(P0, &[Card::Plains, Card::Mountain, Card::Mountain])
        .graveyard(P0, &[Card::ScrapworkMutt])
        .hand(P0, &[EPHEMERATE])
        .actions(&[
            ME.activates(Card::ScrapworkMutt, 1),
            Resolve,
            Resolve,
            ME.no(),
            ME.casts(EPHEMERATE),
            Resolve,
            Resolve,
            advance_to(1, TurnStep::End),
            ME.controls(Card::ScrapworkMutt, 1),
            ME.has(Zone::Exile, Card::ScrapworkMutt, 0),
        ]),
        Scenario::new("Ephemerate returns a stolen creature under its owner's control")
            .interaction(&[Card::ControlMagic])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .battlefield(P1, &[Prop::Vanilla])
            .hand(P0, &[EPHEMERATE, Card::ControlMagic])
            .actions(&[
                ME.casts(Card::ControlMagic),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
                ME.casts(EPHEMERATE),
                Resolve,
                THEM.controls(Prop::Vanilla, 1),
                ME.controls(Prop::Vanilla, 0),
            ]),
        Scenario::new("Ephemerate flickers a creature, rebounds and is cast again next upkeep")
            .interaction(&[Card::TimelessWitness])
            .battlefield(P0, &[Card::Plains, WITNESS])
            .graveyard(P0, &[Prop::Instant, Prop::Sorcery])
            .hand(P0, &[EPHEMERATE])
            .actions(&[
                ME.casts(EPHEMERATE),
                Resolve,
                ME.has(Zone::Exile, EPHEMERATE, 1),
                ME.controls(WITNESS, 1),
                ME.targets(Prop::Instant),
                Resolve,
                ME.has_cards(Zone::Hand, 1),
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                ME.chooses(DecisionKind::CastOffer, EPHEMERATE),
                Resolve,
                ME.targets(Prop::Sorcery),
                Resolve,
                ME.has(Zone::Exile, EPHEMERATE, 0),
                ME.has(Zone::Graveyard, EPHEMERATE, 1),
                ME.has_cards(Zone::Hand, 2),
            ]),
        Scenario::new("A countered Ephemerate goes to the graveyard and does not rebound")
            .battlefield(P0, &[Card::Plains, Prop::Vanilla])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P0, &[EPHEMERATE])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(EPHEMERATE),
                THEM.casts(Prop::Instant),
                ME.has(Zone::Graveyard, EPHEMERATE, 1),
                ME.has(Zone::Exile, EPHEMERATE, 0),
            ]),
        Scenario::new("A rebounded Ephemerate stays in exile when no creature can be targeted")
            .battlefield(P0, &[Card::Plains, Prop::Vanilla])
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island])
            .hand(P0, &[EPHEMERATE])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                ME.casts(EPHEMERATE),
                Resolve,
                ME.has(Zone::Exile, EPHEMERATE, 1),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.casts(Prop::Removal),
                Resolve,
                ME.has(Zone::Hand, Prop::Vanilla, 1),
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                ME.has(Zone::Exile, EPHEMERATE, 1),
                ME.has(Zone::Graveyard, EPHEMERATE, 0),
            ]),
    ];
}
