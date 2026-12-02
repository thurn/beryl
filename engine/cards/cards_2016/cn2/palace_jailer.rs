// Generated from the card store by `just card header`: notes go below the end marker.
//! Palace Jailer {2}{W}{W}
//! Creature — Human Soldier, 2/2
//!
//! When this creature enters, you become the monarch.
//! When this creature enters, exile target creature an opponent controls until an opponent becomes
//! the monarch.
// End of the generated card header.

use crate::prelude::*;

/// The exile is ability 1, which carries the exiled card to the delayed ability 2. That
/// ability waits for the event of an opponent becoming the monarch, so an opponent who
/// already is the monarch does not return the creature. It returns the card even if Palace
/// Jailer has left the battlefield. The monarch's own abilities are those of `THE_MONARCH`.
pub static CARD: CardDef = Printed::PalaceJailer
    .abilities(&[
        Ability::triggered(&Trigger::ENTERS).effect(&become_monarch(you())),
        Ability::triggered(&Trigger::ENTERS)
            .target(&TargetSpec::one(
                TargetKind::Permanent,
                Filter::All(&[
                    Filter::Types(Types::CREATURE),
                    Filter::Whose(&Players::EachOpponent),
                ]),
            ))
            .effect(&sequence(&[exile(target()), delay_with(2, those())])),
        Ability::triggered(
            &Trigger::takes(PlayerDesignation::Monarch, Players::EachOpponent).next(),
        )
        .effect(&return_to_battlefield(carried_object())),
    ])
    .card()
    .creating(&[&crate::designations::THE_MONARCH]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const JAILER: &str = Card::PalaceJailer;

    pub const SCENARIOS: &[Scenario] = &[
        // The Jailer exiles the creature and makes its controller the monarch. The monarch
        // draws at the beginning of their own end step each turn, and the opponent, who is
        // not the monarch, draws only their normal card.
        Scenario::new("Palace Jailer exiles a creature and its controller draws at each of their end steps")
            .hand(P0, &[JAILER])
            .battlefield(P0, &[Card::Plains; 4])
            .battlefield(P1, &[Prop::Vanilla])
            .library(P0, &[Card::Plains; 4])
            .library(P1, &[Card::Plains; 4])
            .actions(&[
                ME.casts(JAILER),
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, JAILER),
                Resolve,
                Resolve,
                THEM.controls(Prop::Vanilla, 0),
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                ME.has_cards(Zone::Hand, 0),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.has_cards(Zone::Hand, 1),
                advance_to(2, TurnStep::End),
                ME.has_cards(Zone::Hand, 1),
                THEM.has_cards(Zone::Hand, 1),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::End),
                Resolve,
                ME.has_cards(Zone::Hand, 3),
            ]),
        // An opponent's creature that deals combat damage to the monarch makes its
        // controller the monarch, which returns the exiled creature. The new monarch then
        // draws at their end step.
        Scenario::new("An opponent's creature that damages the Jailer's controller returns the exiled creature")
            .hand(P0, &[JAILER])
            .battlefield(P0, &[Card::Plains; 4])
            .battlefield(P1, &[Prop::Vanilla, Prop::Flier])
            .library(P0, &[Card::Plains; 4])
            .library(P1, &[Card::Plains; 4])
            .actions(&[
                ME.casts(JAILER),
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, JAILER),
                ME.targets(Prop::Vanilla),
                Resolve,
                Resolve,
                THEM.controls(Prop::Vanilla, 0),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(Prop::Flier),
                advance_to(2, TurnStep::EndOfCombat),
                stack(0),
                THEM.controls(Prop::Vanilla, 1),
                THEM.has(Zone::Exile, Prop::Vanilla, 0),
                advance_to(2, TurnStep::End),
                Resolve,
                THEM.has_cards(Zone::Hand, 2),
                ME.has_cards(Zone::Hand, 1),
            ]),
    ];
}
