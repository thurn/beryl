// Generated from the card store by `just card header`: notes go below the end marker.
//! Living End
//! Sorcery
//!
//! Suspend 3—{2}{B}{B}
//! Each player exiles all creature cards from their graveyard, then sacrifices all creatures they
//! control, then puts all cards they exiled this way onto the battlefield.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::LivingEnd
    .abilities(&[
        Ability::suspend(3, mana("{2}{B}{B}")),
        SUSPEND_UPKEEP,
        SUSPEND_CAST,
        Ability::spell().effect(&sequence(&[
            for_each_player(
                each_player(),
                &exile_linked(cards_in(Zone::Graveyard, &that_player(), creature())),
            ),
            for_each_player(
                each_player(),
                &sacrifice(permanents_controlled_by(&that_player(), creature())),
            ),
            // Each exiled card was exiled from its owner's graveyard, so putting them all onto
            // the battlefield under their owners' control is the same as each player putting
            // the ones they exiled.
            put_onto_battlefield(&PutOnto {
                objects: exiled_with_this(),
                under: None,
                tapped: false,
                linked: true,
                attacking: None,
                counters: None,
            }),
        ])),
    ])
    .card();
#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const END: &str = Card::LivingEnd;
    const BEARS: &str = Card::GrizzlyBears;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 118.6: a card with no mana cost cannot be cast from hand for {0}.
        Scenario::new("Living End cannot be cast from hand")
            .hand(P0, &[END])
            .battlefield(P0, &[Card::Swamp; 4])
            .library(P0, &[Card::Island; 10])
            .library(P1, &[Card::Island; 10])
            .actions(&[ME.can_activate(END, false)]),
        // CR 702.62a: three upkeeps remove the time counters, then it is cast free. Each
        // player's graveyard creatures swap with the creatures on the battlefield.
        Scenario::new("Living End swaps the creatures of both graveyards and battlefields")
            .hand(P0, &[END])
            .battlefield(
                P0,
                &[
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Prop::Vanilla,
                ],
            )
            .battlefield(P1, &[Prop::Vanilla])
            .graveyard(P0, &[BEARS])
            .graveyard(P1, &[BEARS])
            .library(P0, &[Card::Island; 10])
            .library(P1, &[Card::Island; 10])
            .actions(&[
                ME.activates(END, 0),
                ME.has(Zone::Exile, END, 1),
                ME.done_attacking(),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.passes(),
                THEM.done_attacking(),
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                advance_to(3, TurnStep::PrecombatMain),
                ME.passes(),
                ME.done_attacking(),
                advance_to(4, TurnStep::PrecombatMain),
                THEM.passes(),
                THEM.done_attacking(),
                advance_to(5, TurnStep::Upkeep),
                Resolve,
                advance_to(5, TurnStep::PrecombatMain),
                ME.passes(),
                ME.done_attacking(),
                advance_to(6, TurnStep::PrecombatMain),
                THEM.passes(),
                THEM.done_attacking(),
                advance_to(7, TurnStep::Upkeep),
                Resolve,
                Resolve,
                ME.chooses(DecisionKind::CastOffer, END),
                Resolve,
                ME.controls(BEARS, 1),
                THEM.controls(BEARS, 1),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
        // CR 702.62a: "If you don't, it remains exiled." It has no time counters left.
        Scenario::new("Declining the free cast leaves Living End exiled with no counters")
            .hand(P0, &[END])
            .battlefield(P0, &[Card::Swamp; 4])
            .library(P0, &[Card::Island; 10])
            .library(P1, &[Card::Island; 10])
            .actions(&[
                ME.activates(END, 0),
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                advance_to(5, TurnStep::Upkeep),
                Resolve,
                advance_to(7, TurnStep::Upkeep),
                Resolve,
                Resolve,
                ME.answers(DecisionKind::CastOffer, Pick::Pass),
                ME.has(Zone::Exile, END, 1),
            ]),
        // CR 702.62a: the cast trigger is a triggered ability like any other, so a countered
        // trigger leaves the card exiled with no time counters.
        Scenario::new("Countering Living End's cast trigger leaves it exiled")
            .interaction(&[Card::Stifle])
            .hand(P0, &[END, Card::Stifle])
            .battlefield(
                P0,
                &[
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Island,
                ],
            )
            .graveyard(P0, &[BEARS])
            .library(P0, &[Card::Island; 10])
            .library(P1, &[Card::Island; 10])
            .actions(&[
                ME.activates(END, 0),
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                advance_to(5, TurnStep::Upkeep),
                Resolve,
                advance_to(7, TurnStep::Upkeep),
                Resolve,
                ME.casts(Card::Stifle),
                Resolve,
                ME.has(Zone::Exile, END, 1),
                ME.has(Zone::Graveyard, BEARS, 1),
            ]),
        // The sacrificed creatures are exiled by Leyline of the Void instead of dying, so they
        // are not among the cards "they exiled this way" and stay in exile.
        Scenario::new("Living End does not return creatures that Leyline of the Void exiled")
            .interaction(&[Card::LeylineOfTheVoid])
            .hand(P0, &[END])
            .battlefield(
                P0,
                &[
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::LeylineOfTheVoid,
                ],
            )
            .battlefield(P1, &[Prop::Vanilla])
            .graveyard(P0, &[BEARS])
            .library(P0, &[Card::Island; 10])
            .library(P1, &[Card::Island; 10])
            .actions(&[
                ME.activates(END, 0),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.passes(),
                THEM.done_attacking(),
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                advance_to(4, TurnStep::PrecombatMain),
                THEM.passes(),
                THEM.done_attacking(),
                advance_to(5, TurnStep::Upkeep),
                Resolve,
                advance_to(6, TurnStep::PrecombatMain),
                THEM.passes(),
                THEM.done_attacking(),
                advance_to(7, TurnStep::Upkeep),
                Resolve,
                Resolve,
                ME.chooses(DecisionKind::CastOffer, END),
                Resolve,
                ME.controls(BEARS, 1),
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.controls(Prop::Vanilla, 0),
            ]),
    ];
}
