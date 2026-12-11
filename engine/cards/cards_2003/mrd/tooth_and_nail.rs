// Generated from the card store by `just card header`: notes go below the end marker.
//! Tooth and Nail {5}{G}{G}
//! Sorcery
//!
//! Choose one —
//! • Search your library for up to two creature cards, reveal them, put them into your hand, then
//! shuffle.
//! • Put up to two creature cards from your hand onto the battlefield.
//! Entwine {2} (Choose both if you pay the entwine cost.)
// End of the generated card header.

use crate::prelude::*;

/// "Up to two creature cards from your hand" is two optional picks, each followed by putting
/// that creature onto the battlefield, so the second pick is from the hand without the first.
const CHOOSE: Effect = may_choose_hidden(
    you(),
    cards_in(Zone::Hand, &you(), Filter::Types(Types::CREATURE)),
    Prompt::new(Purpose::Look)
        .most(1)
        .places(Place::Battlefield, Place::None),
);

const PUT: Effect = put_onto_battlefield(&PutOnto {
    objects: those(),
    under: None,
    tapped: false,
    linked: false,
    attacking: None,
    counters: None,
});

pub static CARD: CardDef = Printed::ToothAndNail
    .abilities(&[Ability::modal(&Modal {
        tiered: false,
        choose: 1,
        repeat: false,
        extra: None,
        modes: &[
            Mode::new(
                &Effect::Search {
                    player: you(),
                    filter: creature(),
                    count: Amount::Fixed(2),
                    found: Found::RevealToHand,
                },
                &[],
            ),
            Mode::new(&sequence(&[CHOOSE, PUT, CHOOSE, PUT]), &[]),
        ],
        spree: false,
    })])
    .casting(&[CastingOption::Entwine {
        cost: mana("{2}"),
        parts: &[],
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const TOOTH: &str = Card::ToothAndNail;
    const CREATURE: &str = Prop::Vanilla;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Tooth and Nail searches for two creature cards and puts them into hand")
            .hand(P0, &[TOOTH])
            .library(P0, &[CREATURE, CREATURE, Card::Island])
            .battlefield(P0, &[Card::Forest; 7])
            .actions(&[
                ME.casts(TOOTH),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                Resolve,
                ME.picks_up_to(CREATURE),
                ME.picks_up_to(CREATURE),
                ME.has(Zone::Hand, CREATURE, 2),
                ME.controls(CREATURE, 0),
            ]),
        Scenario::new(
            "Tooth and Nail puts up to two creature cards from hand onto the battlefield",
        )
        .hand(P0, &[TOOTH, CREATURE, CREATURE, CREATURE])
        .battlefield(P0, &[Card::Forest; 7])
        .actions(&[
            ME.casts(TOOTH),
            ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
            Resolve,
            ME.picks_up_to(CREATURE),
            ME.picks_up_to(CREATURE),
            ME.controls(CREATURE, 2),
            ME.has(Zone::Hand, CREATURE, 1),
        ]),
        Scenario::new(
            "Entwined Tooth and Nail finds two creatures and puts both onto the battlefield",
        )
        .hand(P0, &[TOOTH])
        .library(P0, &[CREATURE, CREATURE, Card::Island])
        .battlefield(P0, &[Card::Forest; 9])
        .actions(&[
            Action::Cast {
                player: P0,
                card: TOOTH,
                face: FaceIx::FRONT,
                costs: Castings::only(0),
            },
            Resolve,
            ME.picks_up_to(CREATURE),
            ME.picks_up_to(CREATURE),
            ME.picks_up_to(CREATURE),
            ME.picks_up_to(CREATURE),
            ME.controls(CREATURE, 2),
            ME.has(Zone::Hand, CREATURE, 0),
        ]),
        Scenario::new("Tooth and Nail finds the one creature card there is")
            .hand(P0, &[TOOTH])
            .library(P0, &[CREATURE, Card::Island])
            .battlefield(P0, &[Card::Forest; 7])
            .actions(&[
                ME.casts(TOOTH),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                Resolve,
                ME.picks_up_to(CREATURE),
                ME.has(Zone::Hand, CREATURE, 1),
            ]),
    ];
}
