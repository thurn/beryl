// Generated from the card store by `just card header`: notes go below the end marker.
//! Gloom Sower {5}{B}{B}
//! Creature — Horror, 8/6
//!
//! Whenever this creature becomes blocked by a creature, that creature's controller loses 2 life
//! and you gain 2 life.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::GloomSower
    .abilities(&[Ability::triggered(
        &const { Trigger::becomes_blocked_by(&Filter::Types(Types::CREATURE)) },
    )
    .effect(&sequence(&[
        lose_life(controller_of(Objects::TriggeredOn), 2),
        gain_life(you(), 2),
    ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SOWER: &str = Card::GloomSower;

    pub const SCENARIOS: &[Scenario] = &[
        // The blocker returns to its owner's hand before the ability resolves: the player who
        // controlled it as it left still loses the life.
        Scenario::new("Gloom Sower's blocker that left still costs its last controller life")
            .battlefield(P0, &[SOWER, Card::Island, Card::Island, Card::Island])
            .battlefield(P1, &[Prop::Vanilla])
            .hand(P0, &[Prop::Removal])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(SOWER),
                ME.passes(),
                Action::choose(P1, DecisionKind::Blocker, Prop::Vanilla),
                stack(1),
                ME.casts(Prop::Removal),
                stack(2),
                Resolve,
                THEM.has(Zone::Hand, Prop::Vanilla, 1),
                Resolve,
                THEM.life(18),
                ME.life(22),
            ]),
        // The opponent took the blocker with Control Magic, so it blocks for them: its
        // controller loses the life, not its owner.
        Scenario::new("Gloom Sower's blocker's controller loses the life, not its owner")
            .interaction(&[Card::ControlMagic])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[SOWER, Prop::Vanilla])
            .battlefield(P1, &[Card::Island; 4])
            .hand(P1, &[Card::ControlMagic])
            .library(P0, &[Card::Island; 3])
            .library(P1, &[Card::Island; 3])
            .actions(&[
                THEM.casts(Card::ControlMagic),
                THEM.targets(Prop::Vanilla),
                Resolve,
                THEM.controls(Prop::Vanilla, 1),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(SOWER),
                Action::choose(P1, DecisionKind::Blocker, Prop::Vanilla),
                advance_to(3, TurnStep::DeclareBlockers),
                stack(1),
                Resolve,
                THEM.life(18),
                ME.life(22),
            ]),
    ];
}
