// Generated from the card store by `just card header`: notes go below the end marker.
//! Frost Titan {4}{U}{U}
//! Creature — Giant, 6/6
//!
//! Whenever this creature becomes the target of a spell or ability an opponent controls, counter
//! that spell or ability unless its controller pays {2}.
//! Whenever this creature enters or attacks, tap target permanent. It doesn't untap during its
//! controller's next untap step.
// End of the generated card header.

use crate::prelude::*;

/// "Tap target permanent. It doesn't untap during its controller's next untap step."
static TAP_AND_FREEZE: Effect = sequence(&[Effect::Tap(target()), skip_next_untap(target())]);

pub static CARD: CardDef = Printed::FrostTitan
    .abilities(&[
        Ability::triggered(
            &Trigger::BECOMES_TARGET_OF_SPELL_OR_ABILITY.whose(Players::EachOpponent),
        )
        .effect(&unless(
            &counter(Objects::TriggeredOn),
            controller_of(Objects::TriggeredOn),
            Cost::mana(mana("{2}")),
        )),
        when_enters(&TAP_AND_FREEZE).target(&TargetSpec::permanent(Filter::Any)),
        whenever_attacks(&TAP_AND_FREEZE)
            .target(&TargetSpec::permanent(Filter::Any))
            .in_paragraph_before(),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const TITAN: &str = Card::FrostTitan;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Frost Titan counters an opponent's ability unless {2} is paid")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[TITAN])
            .battlefield(P1, &[Prop::Planeswalker, Card::Island, Card::Island])
            .actions(&[
                THEM.activates(Prop::Planeswalker, 2),
                stack(2),
                Resolve,
                THEM.yes(),
                THEM.tapped(Card::Island, 2),
                stack(1),
                Resolve,
                ME.has(Zone::Hand, TITAN, 1),
            ]),
        Scenario::new("Declining to pay for Frost Titan counters the opponent's ability")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[TITAN])
            .battlefield(P1, &[Prop::Planeswalker, Card::Island, Card::Island])
            .actions(&[
                THEM.activates(Prop::Planeswalker, 2),
                stack(2),
                Resolve,
                THEM.no(),
                stack(0),
                ME.controls(TITAN, 1),
                THEM.controls(Prop::Planeswalker, 1),
            ]),
        Scenario::new("Frost Titan counters an opposing spell unless its controller pays {2}")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[TITAN])
            .battlefield(P1, &[Card::Island; 5])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                THEM.casts(Prop::Removal),
                stack(2),
                Resolve,
                THEM.no(),
                stack(0),
                ME.controls(TITAN, 1),
            ]),
        Scenario::new("Frost Titan does not counter a spell that targets another creature")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[TITAN, Prop::Vanilla])
            .battlefield(P1, &[Card::Island; 5])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                THEM.casts(Prop::Removal),
                THEM.targets(Prop::Vanilla),
                stack(1),
                Resolve,
                stack(0),
                ME.has(Zone::Hand, Prop::Vanilla, 1),
                ME.controls(TITAN, 1),
            ]),
        Scenario::new("Frost Titan's enter trigger taps a land that stays tapped")
            .battlefield(P0, &[Card::Island; 6])
            .hand(P0, &[TITAN])
            .battlefield(P1, &[Card::Plains])
            .actions(&[
                ME.casts(TITAN),
                Resolve,
                ME.targets(Card::Plains),
                stack(1),
                Resolve,
                THEM.tapped(Card::Plains, 1),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.tapped(Card::Plains, 1),
            ]),
        Scenario::new("Frost Titan's enter trigger taps a land that is already tapped")
            .battlefield(P0, &[Card::Island; 6])
            .hand(P0, &[TITAN])
            .permanents(P1, &[Permanent::new(Card::Plains).tapped()])
            .actions(&[
                ME.casts(TITAN),
                Resolve,
                ME.targets(Card::Plains),
                stack(1),
                Resolve,
                THEM.tapped(Card::Plains, 1),
            ]),
    ];
}
