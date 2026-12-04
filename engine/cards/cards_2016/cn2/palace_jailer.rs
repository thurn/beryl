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
    const SPIRIT_TOKEN: &str = "Spirit Token";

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
        // The opponent attacks with a creature the monarch owns. Its controller becomes
        // the monarch, which returns the exiled creature and gives the new monarch an
        // end-step draw.
        Scenario::new("An opponent's creature that damages the Jailer's controller returns the exiled creature")
            .interaction(&[Card::ControlMagic])
            .at(2, P1, TurnStep::PrecombatMain)
            .hand(P0, &[JAILER])
            .hand(P1, &[Card::ControlMagic])
            .battlefield(P0, &[Card::Plains, Card::Plains, Card::Plains, Card::Plains, Prop::Flier])
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island, Card::Island, Prop::Vanilla])
            .library(P0, &[Card::Plains; 4])
            .library(P1, &[Card::Plains; 4])
            .actions(&[
                THEM.casts(Card::ControlMagic),
                THEM.targets(Prop::Flier),
                Resolve,
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.done_attacking(),
                advance_to(3, TurnStep::PrecombatMain),
                ME.casts(JAILER),
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, JAILER),
                ME.targets(Prop::Vanilla),
                Resolve,
                Resolve,
                THEM.controls(Prop::Vanilla, 0),
                advance_to(3, TurnStep::End),
                Resolve,
                advance_to(4, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(Prop::Flier),
                advance_to(4, TurnStep::EndOfCombat),
                stack(0),
                THEM.controls(Prop::Vanilla, 1),
                THEM.has(Zone::Exile, Prop::Vanilla, 0),
                advance_to(4, TurnStep::End),
                Resolve,
                THEM.has_cards(Zone::Hand, 2),
                ME.has_cards(Zone::Hand, 2),
            ]),
        // The exile is not tied to the Jailer: when Flickerwisp blinks the Jailer, the creature
        // it exiled stays exiled. The Jailer comes back at the next end step with both enters
        // triggers again, so the opponent's second creature is exiled as well.
        Scenario::new("Palace Jailer blinked by Flickerwisp leaves its first creature exiled and exiles another")
            .interaction(&[Card::Flickerwisp])
            .hand(P0, &[JAILER, Card::Flickerwisp])
            .battlefield(P0, &[Card::Plains; 7])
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
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                ME.casts(Card::Flickerwisp),
                Resolve,
                ME.targets(JAILER),
                Resolve,
                ME.controls(JAILER, 0),
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.controls(Prop::Flier, 1),
                advance_to(1, TurnStep::PostcombatMain),
                ME.passes(),
                ME.chooses(DecisionKind::TriggerOrder, Card::Flickerwisp),
                Resolve,
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, JAILER),
                Resolve,
                Resolve,
                ME.controls(JAILER, 1),
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.has(Zone::Exile, Prop::Flier, 1),
                THEM.controls(Prop::Flier, 0),
            ]),
        // A token that is exiled ceases to exist ([CR 111.7]), so nothing is exiled for the
        // delayed ability to return. The opponent's Staff of the Storyteller makes the token
        // on their own turn, and the Jailer exiles it on the next one.
        //
        // [CR 111.7]: https://yawgatog.com/resources/magic-rules/#R1117
        Scenario::new("Palace Jailer exiling a token leaves nothing to return")
            .interaction(&[Card::StaffOfTheStoryteller])
            .at(2, P1, TurnStep::PrecombatMain)
            .hand(P0, &[JAILER])
            .hand(P1, &[Card::StaffOfTheStoryteller])
            .battlefield(P0, &[Card::Plains; 4])
            .battlefield(P1, &[Card::Plains; 2])
            .library(P0, &[Card::Plains; 4])
            .library(P1, &[Card::Plains; 4])
            .actions(&[
                THEM.casts(Card::StaffOfTheStoryteller),
                Resolve,
                Resolve,
                Resolve,
                THEM.controls(SPIRIT_TOKEN, 1),
                advance_to(3, TurnStep::PrecombatMain),
                ME.casts(JAILER),
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, JAILER),
                Resolve,
                Resolve,
                THEM.controls(SPIRIT_TOKEN, 0),
                THEM.has(Zone::Exile, SPIRIT_TOKEN, 0),
            ]),
        // Notion Thief replaces the monarch's end-step draw when it stays on the battlefield:
        // Palace Jailer exiles the opponent's other creature, so Notion Thief is still there
        // at the end step and its controller draws instead of the monarch.
        Scenario::new("The monarch's draw is replaced by an opponent's Notion Thief")
            .interaction(&[Card::NotionThief])
            .hand(P0, &[JAILER])
            .battlefield(P0, &[Card::Plains; 4])
            .battlefield(P1, &[Card::NotionThief, Prop::Vanilla])
            .library(P0, &[Card::Plains; 4])
            .library(P1, &[Card::Island; 4])
            .actions(&[
                ME.casts(JAILER),
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, JAILER),
                ME.targets(Prop::Vanilla),
                Resolve,
                Resolve,
                THEM.controls(Card::NotionThief, 1),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.has_cards(Zone::Hand, 0),
                THEM.has_cards(Zone::Hand, 1),
            ]),
    ];
}
