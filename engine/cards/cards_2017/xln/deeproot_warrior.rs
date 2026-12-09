// Generated from the card store by `just card header`: notes go below the end marker.
//! Deeproot Warrior {1}{G}
//! Creature — Merfolk Warrior, 2/2
//!
//! Whenever this creature becomes blocked, it gets +1/+1 until end of turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DeeprootWarrior
    .abilities(&[
        Ability::triggered(&Trigger::BECOMES_BLOCKED).effect(&modify(
            Objects::TriggeredOn,
            &[Modification::ModifyPt(1, 1)],
            Duration::EndOfTurn,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const WARRIOR: &str = Card::DeeprootWarrior;

    pub const SCENARIOS: &[Scenario] = &[
        // The bonus lasts until end of turn: by the opponent's upkeep it is 2/2 again.
        Scenario::new("Deeproot Warrior's bonus ends at end of turn")
            .battlefield(P0, &[WARRIOR])
            .battlefield(P1, &[Prop::Vanilla])
            .library(P0, &[Card::Island; 3])
            .library(P1, &[Card::Island; 3])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(WARRIOR),
                Action::choose(P1, DecisionKind::Blocker, Prop::Vanilla),
                advance_to(1, TurnStep::DeclareBlockers),
                stack(1),
                Resolve,
                ME.pt(WARRIOR, 3, 3),
                advance_to(2, TurnStep::Upkeep),
                ME.controls(WARRIOR, 1),
                ME.pt(WARRIOR, 2, 2),
            ]),
    ];
}
