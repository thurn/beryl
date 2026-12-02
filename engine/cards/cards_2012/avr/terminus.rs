// Generated from the card store by `just card header`: notes go below the end marker.
//! Terminus {4}{W}{W}
//! Sorcery
//!
//! Put all creatures on the bottom of their owners' libraries.
//! Miracle {W} (You may cast this card for its miracle cost when you draw it if it's the first card
//! you drew this turn.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Terminus
    .abilities(&[
        Ability::spell().effect(&put_into_library(
            permanents(creature()),
            LibraryPosition::BottomAnyOrder,
        )),
        Ability::miracle(),
    ])
    .casting(&[CastingOption::Miracle(mana("{W}"))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const TERMINUS: &str = Card::Terminus;

    pub const SCENARIOS: &[Scenario] = &[
        // Two creatures each: every owner puts their own on the bottom in an order they pick.
        Scenario::new("Terminus puts every creature on the bottom of its owner's library")
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[TERMINUS])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Prop::Vanilla,
                    Prop::Flier,
                ],
            )
            .battlefield(P1, &[Prop::GreenCreature, Prop::GreenWhiteCreature])
            .library(P0, &[Card::Plains, Card::Plains])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.casts(TERMINUS),
                Resolve,
                ME.deciding(DecisionKind::ChooseObject, 2),
                ME.picks(Prop::Vanilla),
                THEM.deciding(DecisionKind::ChooseObject, 2),
                THEM.picks(Prop::GreenCreature),
                ME.controls(Prop::Vanilla, 0),
                ME.controls(Prop::Flier, 0),
                THEM.controls(Prop::GreenCreature, 0),
                THEM.controls(Prop::GreenWhiteCreature, 0),
                ME.has_cards(Zone::Library, 4),
                // Their two and the two creatures, less the card they draw for their turn.
                THEM.has_cards(Zone::Library, 3),
            ]),
        // The first card drawn in the turn, revealed as it is drawn, is cast for {W}.
        Scenario::new("Terminus cast for its miracle cost as the first draw")
            .at(2, P1, TurnStep::End)
            .battlefield(P0, &[Card::Plains, Prop::Vanilla])
            .battlefield(P1, &[Prop::Flier])
            .library(P0, &[TERMINUS, Card::Plains, Card::Plains])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.yes(),
                Resolve,
                ME.chooses(DecisionKind::CastOffer, TERMINUS),
                Resolve,
                ME.controls(Prop::Vanilla, 0),
                THEM.controls(Prop::Flier, 0),
                // Cast for {W}, not free.
                ME.tapped(Card::Plains, 1),
                ME.has(Zone::Graveyard, TERMINUS, 1),
            ]),
    ];
}
