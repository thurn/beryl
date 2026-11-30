// Generated from the card store by `just card header`: notes go below the end marker.
//! Era of Enlightenment {1}{W}
//! Enchantment — Saga
//!
//! (As this Saga enters and after your draw step, add a lore counter.)
//! I — Scry 2.
//! II — You gain 2 life.
//! III — Exile this Saga, then return it to the battlefield transformed under your control.
//!
//! Hand of Enlightenment
//! Enchantment Creature — Human Monk, 2/2
//!
//! First strike
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = card_with_shape(
    Card::EraOfEnlightenment,
    PrintedShape::EraOfEnlightenment,
    &[
        Printed::EraOfEnlightenment.abilities(&[
            Ability::chapter(1).effect(&scry(you(), 2)),
            Ability::chapter(2).effect(&gain_life(you(), 2)),
            Ability::chapter(3).effect(&sequence(&[
                exile(this()),
                return_transformed_under(those(), you()),
            ])),
        ]),
        Printed::HandOfEnlightenment.keywords(Keywords::FIRST_STRIKE),
    ],
);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ERA: &str = Card::EraOfEnlightenment;
    const HAND: &str = "Hand of Enlightenment";
    const MAGIC: &str = Card::ControlMagic;
    const COPY: &str = Card::CleverImpersonator;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("A stolen Saga returns transformed under its chapter ability's controller")
            .interaction(&[MAGIC, Card::Opalescence])
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(
                P0,
                &[
                    Card::Opalescence,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .hand(P0, &[MAGIC])
            .permanents(P1, &[Permanent::new(ERA).counters(CounterKind::Lore, 2)])
            .library(P0, &[Card::Plains; 2])
            .library(P1, &[Card::Island; 2])
            .actions(&[
                ME.casts(MAGIC),
                Resolve,
                ME.controls(ERA, 1),
                advance_to(3, TurnStep::PrecombatMain),
                Resolve,
                ME.controls(HAND, 1),
                THEM.controls(HAND, 0),
                ME.has(Zone::Graveyard, MAGIC, 1),
            ]),
        Scenario::new("A single-faced copy of a transforming Saga stays in exile")
            .interaction(&[COPY])
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Island; 4])
            .permanents(P1, &[Permanent::new(ERA).counters(CounterKind::Lore, 1)])
            .hand(P0, &[COPY])
            .library(P0, &[Card::Island, Card::Forest, Card::Plains])
            .library(P1, &[Card::Island; 3])
            .actions(&[
                ME.casts(COPY),
                Resolve,
                ME.picks_up_to(ERA),
                ME.counters(ERA, CounterKind::Lore, 1),
                Resolve,
                ME.picks_up_to(Card::Forest),
                ME.done_picking(),
                advance_to(3, TurnStep::PrecombatMain),
                Resolve,
                ME.life(22),
                advance_to(5, TurnStep::PrecombatMain),
                Resolve,
                ME.has(Zone::Exile, COPY, 1),
                ME.controls(HAND, 0),
                THEM.controls(HAND, 1),
            ]),
    ];
}
