//! Defender ([CR 702.3](https://yawgatog.com/resources/magic-rules/#R7023)), on Carnivorous
//! Plant, complete from the card store with `Keywords::DEFENDER`.

use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{Action, P0, P1, Scenario};
use vellum_scenario_types::{ME, THEM, advance_to};

use crate::names;

/// A 4/5 with defender.
pub const PLANT: &str = names::CARNIVOROUS_PLANT;
/// A 2/2.
const BEARS: &str = names::BALDUVIAN_BEARS;

/// Carnivorous Plant is not offered as an attacker
/// ([CR 702.3b](https://yawgatog.com/resources/magic-rules/#R7023b)): "A creature with defender
/// can't attack." The two candidates are Balduvian Bears and declaring no attackers. On the next
/// turn the Plant blocks the other player's Balduvian Bears and kills them: defender changes
/// nothing about blocking.
pub const SCENARIOS: &[Scenario] = &[Scenario::new("Defender can't attack but can block")
    .battlefield(P0, &[PLANT, BEARS])
    .battlefield(P1, &[BEARS])
    .library(P0, &[names::FOREST, names::FOREST])
    .library(P1, &[names::FOREST, names::FOREST])
    .actions(&[
        advance_to(1, TurnStep::BeginningOfCombat),
        ME.passes(),
        ME.deciding(DecisionKind::Attacker, 2),
        ME.attacks_with(BEARS),
        THEM.answers(DecisionKind::Blocker, vellum_scenario::Pick::Done),
        advance_to(1, TurnStep::EndOfCombat),
        THEM.life(18),
        advance_to(2, TurnStep::BeginningOfCombat),
        THEM.passes(),
        THEM.attacks_with(BEARS),
        Action::choose(P0, DecisionKind::Blocker, PLANT),
        advance_to(2, TurnStep::EndOfCombat),
        THEM.has(Zone::Graveyard, BEARS, 1),
        ME.has(Zone::Battlefield, PLANT, 1),
        ME.life(20),
    ])];
