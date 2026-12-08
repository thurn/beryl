// Generated from the card store by `just card header`: notes go below the end marker.
//! Warping Wail {1}{C}
//! Instant
//!
//! ({C} represents colorless mana.)
//! Choose one —
//! • Exile target creature with power or toughness 1 or less.
//! • Counter target sorcery spell.
//! • Create a 1/1 colorless Eldrazi Scion creature token. It has "Sacrifice this token: Add {C}."
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::ELDRAZI_SCION;

pub static CARD: CardDef = Printed::WarpingWail
    .abilities(&[Ability::modal(&Modal {
        tiered: false,
        choose: 1,
        repeat: false,
        extra: None,
        modes: &[
            Mode::new(
                &exile(target()),
                &[TargetSpec::permanent(Filter::All(&[
                    creature(),
                    Filter::AnyOf(&[Filter::PowerAtMost(1), Filter::ToughnessAtMost(1)]),
                ]))],
            ),
            Mode::new(
                &counter(target()),
                &[TargetSpec::one(
                    TargetKind::Spell,
                    Filter::Types(Types::SORCERY),
                )],
            ),
            Mode::new(&create_tokens(you(), &ELDRAZI_SCION, 1), &[]),
        ],
    })])
    .card()
    .creating(&[&ELDRAZI_SCION]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SPELL: &str = Card::WarpingWail;
    const SCION: &str = "Eldrazi Scion Token";

    const fn mode(n: u8) -> Action {
        ME.answers(DecisionKind::Mode, Pick::Number { n })
    }

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Wail exiles a creature with low power or low toughness")
            .interaction(&[Card::StripMine, Card::HornedTurtle, Card::RegathanFirecat])
            .hand(P0, &[SPELL, SPELL])
            .battlefield(P0, &[Card::StripMine; 4])
            .battlefield(
                P1,
                &[
                    Card::HornedTurtle,
                    Card::RegathanFirecat,
                    Prop::GreenCreature,
                ],
            )
            .actions(&[
                ME.casts(SPELL),
                mode(0),
                ME.targets(Card::HornedTurtle),
                Resolve,
                ME.casts(SPELL),
                mode(0),
                Resolve,
                THEM.has(Zone::Exile, Card::HornedTurtle, 1),
                THEM.has(Zone::Exile, Card::RegathanFirecat, 1),
                THEM.controls(Prop::GreenCreature, 1),
            ]),
        Scenario::new("Wail counters a sorcery underneath an instant")
            .interaction(&[Card::StripMine])
            .hand(P0, &[SPELL, Prop::Instant])
            .battlefield(
                P0,
                &[
                    Card::StripMine,
                    Card::StripMine,
                    Card::Island,
                    Card::Island,
                    Prop::GreenCreature,
                ],
            )
            .hand(P1, &[Prop::Sorcery])
            .battlefield(P1, &[Card::Plains])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Prop::Sorcery),
                ME.casts(Prop::Instant),
                ME.casts(SPELL),
                mode(1),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Sorcery, 1),
            ]),
        Scenario::new("Wail creates a Scion that sacrifices for colorless mana")
            .interaction(&[Card::StripMine, Card::SpatialContortion])
            .hand(P0, &[SPELL, Card::SpatialContortion])
            .battlefield(
                P0,
                &[
                    Card::StripMine,
                    Card::StripMine,
                    Card::Island,
                    Prop::GreenCreature,
                ],
            )
            .actions(&[
                ME.casts(SPELL),
                mode(2),
                Resolve,
                ME.token_pt(SCION, 1, 1),
                ME.casts(Card::SpatialContortion),
                ME.controls(SCION, 0),
            ]),
    ];
}
