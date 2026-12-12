//! Firebending ([CR 702.189](https://yawgatog.com/resources/magic-rules/#R702189)), on Fire
//! Sages.

use vellum_engine::TurnStep;
use vellum_engine::card::ManaColor;
use vellum_scenario::{P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, advance_to, stack};

use crate::{names, props};

/// A 2/2 with firebending 1.
pub const SAGES: &str = names::FIRE_SAGES;
/// "{1}{R}: Destroy target artifact.", an instant.
const SHATTER: &str = names::SHATTER;
/// An artifact for Shatter to destroy.
const ARTIFACT: &str = props::ARTIFACT.card;

/// Fire Sages attacks, and its firebending adds {R}, which is still in the pool in the declare
/// blockers step: with a Mountain it pays for Shatter there. Nothing is left of it by the second
/// main phase.
pub const SCENARIOS: &[Scenario] =
    &[
        Scenario::new("Firebending mana pays part of an instant in the declare blockers step")
            .interaction(&[SHATTER])
            .battlefield(P0, &[SAGES, names::MOUNTAIN])
            .hand(P0, &[SHATTER])
            .battlefield(P1, &[ARTIFACT])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(SAGES),
                advance_to(1, TurnStep::DeclareAttackers),
                stack(1),
                ME.mana(ManaColor::Red, 0),
                Resolve,
                ME.mana(ManaColor::Red, 1),
                advance_to(1, TurnStep::DeclareBlockers),
                ME.mana(ManaColor::Red, 1),
                ME.casts(SHATTER),
                Resolve,
                THEM.controls(ARTIFACT, 0),
                ME.mana(ManaColor::Red, 0),
                ME.tapped(names::MOUNTAIN, 1),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(18),
            ]),
    ];
