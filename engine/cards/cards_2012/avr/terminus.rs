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
        // Brainstorm draws one card at a time, so the first card of the turn is the miracle
        // card: it is revealed after Brainstorm finishes, and cast for {W}.
        Scenario::new("Terminus as the first card Brainstorm draws on the opponent's turn")
            .interaction(&[Card::Brainstorm])
            .at(2, P1, TurnStep::PrecombatMain)
            .hand(P0, &[Card::Brainstorm])
            .battlefield(P0, &[Card::Island, Card::Plains, Prop::Vanilla])
            .battlefield(P1, &[Prop::Flier])
            .library(P0, &[TERMINUS, Card::Plains, Card::Plains, Card::Plains])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.casts(Card::Brainstorm),
                Resolve,
                ME.yes(),
                ME.picks(Card::Plains),
                ME.picks(Card::Plains),
                Resolve,
                ME.chooses(DecisionKind::CastOffer, TERMINUS),
                Resolve,
                ME.controls(Prop::Vanilla, 0),
                THEM.controls(Prop::Flier, 0),
                ME.has(Zone::Graveyard, TERMINUS, 1),
            ]),
        // The card is drawn either way: declining the reveal keeps it in hand, and it cannot be
        // cast for its miracle cost afterwards.
        Scenario::new("Terminus declined as a miracle stays in hand")
            .at(2, P1, TurnStep::End)
            .battlefield(P0, &[Card::Plains, Prop::Vanilla])
            .library(P0, &[TERMINUS, Card::Plains, Card::Plains])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.no(),
                ME.has(Zone::Hand, TERMINUS, 1),
                ME.controls(Prop::Vanilla, 1),
                ME.tapped(Card::Plains, 0),
            ]),
        // Brainstorm puts the miracle card back before its trigger resolves, so it is no longer
        // in hand to be cast.
        Scenario::new("Terminus put back before its miracle trigger resolves is not cast")
            .interaction(&[Card::Brainstorm])
            .at(2, P1, TurnStep::PrecombatMain)
            .hand(P0, &[Card::Brainstorm])
            .battlefield(P0, &[Card::Island, Card::Plains, Prop::Vanilla])
            .library(P0, &[TERMINUS, Card::Plains, Card::Plains, Card::Plains])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.casts(Card::Brainstorm),
                Resolve,
                ME.yes(),
                ME.picks(TERMINUS),
                ME.picks(Card::Plains),
                Resolve,
                ME.has(Zone::Hand, TERMINUS, 0),
                ME.controls(Prop::Vanilla, 1),
                ME.tapped(Card::Plains, 0),
            ]),
        // The miracle cost is an alternative cost, and Thalia's increase is added to it.
        Scenario::new("Thalia adds {1} to Terminus's miracle cost")
            .interaction(&[Card::ThaliaGuardianOfThraben])
            .at(2, P1, TurnStep::End)
            .battlefield(P0, &[Card::Plains, Card::Plains, Prop::Vanilla])
            .battlefield(P1, &[Card::ThaliaGuardianOfThraben])
            .library(P0, &[TERMINUS, Card::Plains, Card::Plains])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.yes(),
                Resolve,
                ME.chooses(DecisionKind::CastOffer, TERMINUS),
                Resolve,
                ME.tapped(Card::Plains, 2),
                ME.controls(Prop::Vanilla, 0),
                ME.has(Zone::Graveyard, TERMINUS, 1),
            ]),
        // Narset's ability puts the card into hand without drawing it, so there is no miracle.
        Scenario::new("Terminus put into hand by Narset is not a miracle")
            .interaction(&[Card::NarsetParterOfVeils])
            .battlefield(P0, &[Card::NarsetParterOfVeils, Card::Plains, Prop::Vanilla])
            .library(P0, &[TERMINUS, Card::Plains, Card::Plains, Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.activates(Card::NarsetParterOfVeils, 1),
                Resolve,
                ME.yes(),
                ME.picks(TERMINUS),
                ME.has(Zone::Hand, TERMINUS, 1),
                ME.controls(Prop::Vanilla, 1),
            ]),
        // As the second card drawn it is not the first card drawn this turn, so there is no
        // miracle offer and it stays in hand.
        Scenario::new("Terminus as the second card Brainstorm draws is not offered")
            .interaction(&[Card::Brainstorm])
            .at(2, P1, TurnStep::PrecombatMain)
            .hand(P0, &[Card::Brainstorm])
            .battlefield(P0, &[Card::Island, Card::Plains, Prop::Vanilla])
            .battlefield(P1, &[Prop::Flier])
            .library(P0, &[Card::Plains, TERMINUS, Card::Plains, Card::Plains])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.casts(Card::Brainstorm),
                Resolve,
                ME.picks(Card::Plains),
                ME.picks(Card::Plains),
                ME.has(Zone::Hand, TERMINUS, 1),
                ME.controls(Prop::Vanilla, 1),
                THEM.controls(Prop::Flier, 1),
            ]),
    ];
}
