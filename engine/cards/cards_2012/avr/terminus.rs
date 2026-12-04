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
        // Brainstorm draws one card at a time, so the card it draws first is the first card
        // drawn this turn, even on the opponent's turn. Terminus is revealed and cast for {W}
        // after Brainstorm has finished.
        Scenario::new("Terminus as the first card Brainstorm draws on the opponent's turn")
            .interaction(&[Card::Brainstorm])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Plains, Card::Island, Prop::Vanilla])
            .battlefield(P1, &[Prop::Flier])
            .hand(P0, &[Card::Brainstorm])
            .library(P0, &[TERMINUS, Card::Plains, Card::Swamp, Card::Forest])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.casts(Card::Brainstorm),
                Resolve,
                ME.yes(),
                ME.picks(Card::Plains),
                ME.picks(Card::Swamp),
                Resolve,
                ME.chooses(DecisionKind::CastOffer, TERMINUS),
                Resolve,
                ME.controls(Prop::Vanilla, 0),
                THEM.controls(Prop::Flier, 0),
                ME.has(Zone::Graveyard, TERMINUS, 1),
            ]),
        // Terminus is the second card Brainstorm draws, so it is not the first card drawn this
        // turn: nothing triggers and it stays in hand.
        Scenario::new("Terminus as the second card Brainstorm draws is not offered")
            .interaction(&[Card::Brainstorm])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Plains, Card::Island, Prop::Vanilla])
            .battlefield(P1, &[Prop::Flier])
            .hand(P0, &[Card::Brainstorm])
            .library(P0, &[Card::Plains, TERMINUS, Card::Swamp, Card::Forest])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.casts(Card::Brainstorm),
                Resolve,
                ME.picks(Card::Plains),
                ME.picks(Card::Swamp),
                stack(0),
                ME.has(Zone::Hand, TERMINUS, 1),
                ME.controls(Prop::Vanilla, 1),
                THEM.controls(Prop::Flier, 1),
            ]),
        // Terminus is revealed as the first card drawn, but Brainstorm's put-back, which
        // finishes before the miracle trigger resolves, puts it on top of the library. A card
        // that left the hand can't be cast for its miracle cost.
        Scenario::new("Terminus put back by Brainstorm before the miracle trigger resolves")
            .interaction(&[Card::Brainstorm])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Plains, Card::Island, Prop::Vanilla])
            .battlefield(P1, &[Prop::Flier])
            .hand(P0, &[Card::Brainstorm])
            .library(P0, &[TERMINUS, Card::Plains, Card::Swamp, Card::Forest])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.casts(Card::Brainstorm),
                Resolve,
                ME.yes(),
                ME.picks(TERMINUS),
                ME.picks(Card::Plains),
                Resolve,
                stack(0),
                ME.has(Zone::Library, TERMINUS, 1),
                ME.controls(Prop::Vanilla, 1),
                THEM.controls(Prop::Flier, 1),
            ]),
        // Revealing the first card drawn is optional, and a card not revealed can't be cast for
        // its miracle cost later. It was still drawn, so it is in the hand.
        Scenario::new("Terminus drawn first and not revealed stays in hand")
            .at(2, P1, TurnStep::End)
            .battlefield(P0, &[Card::Plains, Prop::Vanilla])
            .battlefield(P1, &[Prop::Flier])
            .library(P0, &[TERMINUS, Card::Plains, Card::Plains])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.no(),
                stack(0),
                ME.has(Zone::Hand, TERMINUS, 1),
                ME.controls(Prop::Vanilla, 1),
                THEM.controls(Prop::Flier, 1),
            ]),
        // A card put into the hand by an effect that doesn't say "draw" was not drawn, so it
        // has no miracle trigger.
        Scenario::new("Terminus put into the hand by Narset's minus two is not drawn")
            .interaction(&[Card::NarsetParterOfVeils])
            .battlefield(P0, &[Card::NarsetParterOfVeils, Prop::Vanilla])
            .library(
                P0,
                &[
                    Card::Plains,
                    TERMINUS,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.activates(Card::NarsetParterOfVeils, 1),
                Resolve,
                ME.yes(),
                stack(0),
                ME.has(Zone::Hand, TERMINUS, 1),
                ME.controls(Prop::Vanilla, 1),
            ]),
        // The miracle cost {W} is the cost Trinisphere raises to three mana, so all three
        // Plains are tapped for it.
        Scenario::new("Trinisphere raises Terminus's miracle cost to three")
            .interaction(&[Card::Trinisphere])
            .at(2, P1, TurnStep::End)
            .battlefield(
                P0,
                &[Card::Plains, Card::Plains, Card::Plains, Prop::Vanilla],
            )
            .battlefield(P1, &[Card::Trinisphere, Prop::Flier])
            .library(P0, &[TERMINUS, Card::Plains, Card::Plains])
            .library(P1, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.yes(),
                Resolve,
                ME.chooses(DecisionKind::CastOffer, TERMINUS),
                Resolve,
                ME.tapped(Card::Plains, 3),
                ME.controls(Prop::Vanilla, 0),
                THEM.controls(Prop::Flier, 0),
            ]),
    ];
}
