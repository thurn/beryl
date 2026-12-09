//! Abilities that trigger on blocks: "becomes blocked" once for each attacker, and "becomes
//! blocked by a creature" once for each creature that blocks it ([CR 509.3c], [CR 509.3d]).
//!
//! [CR 509.3c]: https://yawgatog.com/resources/magic-rules/#R5093c
//! [CR 509.3d]: https://yawgatog.com/resources/magic-rules/#R5093d

use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{Action, P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, advance_to, stack};

use crate::{names, props};

const GROUND: &str = props::VANILLA.card;
const BEARS: &str = props::GREEN_CREATURE.card;

/// Gloom Sower attacks and both of the defending player's creatures block it: its ability
/// triggers once for each of them, so that player loses 4 life and Gloom Sower's controller
/// gains 4.
pub const BLOCKED_BY_EACH: &[Scenario] =
    &[
        Scenario::new("Gloom Sower blocked by two creatures triggers once for each blocker")
            .battlefield(P0, &[names::GLOOM_SOWER])
            .battlefield(P1, &[GROUND, BEARS])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(names::GLOOM_SOWER),
                Action::choose(P1, DecisionKind::Blocker, GROUND),
                Action::choose(P1, DecisionKind::Blocker, BEARS),
                ME.chooses(DecisionKind::TriggerOrder, names::GLOOM_SOWER),
                stack(2),
                Resolve,
                Resolve,
                THEM.life(16),
                ME.life(24),
                ME.passes(),
                ME.chooses(DecisionKind::DamageDivision, GROUND),
                ME.chooses(DecisionKind::DamageDivision, BEARS),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.has(Zone::Graveyard, GROUND, 1),
                THEM.has(Zone::Graveyard, BEARS, 1),
            ]),
    ];

/// Deeproot Warrior blocked by two creatures becomes blocked once, so it gets +1/+1 once.
pub const BLOCKED_ONCE: &[Scenario] =
    &[
        Scenario::new("Deeproot Warrior blocked by two creatures gets +1/+1 once")
            .battlefield(P0, &[names::DEEPROOT_WARRIOR])
            .battlefield(P1, &[GROUND, BEARS])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(names::DEEPROOT_WARRIOR),
                Action::choose(P1, DecisionKind::Blocker, GROUND),
                Action::choose(P1, DecisionKind::Blocker, BEARS),
                advance_to(1, TurnStep::DeclareBlockers),
                stack(1),
                Resolve,
                ME.pt(names::DEEPROOT_WARRIOR, 3, 3),
                ME.passes(),
                ME.chooses(DecisionKind::DamageDivision, GROUND),
                ME.chooses(DecisionKind::DamageDivision, BEARS),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.has(Zone::Graveyard, GROUND, 1),
                THEM.has(Zone::Graveyard, BEARS, 1),
                ME.has(Zone::Graveyard, names::DEEPROOT_WARRIOR, 1),
            ]),
    ];
