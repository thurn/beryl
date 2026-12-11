//! Vanishing ([CR 702.63](https://yawgatog.com/resources/magic-rules/#R70263)), on Keldon
//! Marauders, which also has "When this creature enters or leaves the battlefield, it deals 1
//! damage to target player or planeswalker."

use vellum_engine::state::CounterKind;
use vellum_engine::{TurnStep, Zone};
use vellum_scenario::{P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, advance_to, stack};

use crate::names;

/// A 3/3 with vanishing 2 that deals 1 damage as it enters and as it leaves.
pub const MARAUDERS: &str = names::KELDON_MARAUDERS;

/// Keldon Marauders enters with two time counters and deals 1 damage. Each of its
/// controller's upkeeps removes one ([CR 702.63a]): "At the beginning of your upkeep, if this
/// permanent has a time counter on it, remove a time counter from it," and when the second
/// upkeep removes the last, "When the last time counter is removed from this permanent,
/// sacrifice it" triggers. Leaving the battlefield deals 1 damage again.
///
/// [CR 702.63a]: https://yawgatog.com/resources/magic-rules/#R70263a
pub const SCENARIOS: &[Scenario] = &[Scenario::new(
    "Vanishing counts down two upkeeps and sacrifices Keldon Marauders, which deals damage both ways",
)
.hand(P0, &[MARAUDERS])
.battlefield(P0, &[names::MOUNTAIN, names::MOUNTAIN])
.library(P0, &[names::MOUNTAIN; 4])
.library(P1, &[names::ISLAND; 4])
.actions(&[
    ME.casts(MARAUDERS),
    Resolve,
    ME.targets_player(THEM),
    Resolve,
    THEM.life(19),
    ME.counters(MARAUDERS, CounterKind::Time, 2),
    advance_to(3, TurnStep::Upkeep),
    stack(1),
    Resolve,
    ME.counters(MARAUDERS, CounterKind::Time, 1),
    ME.controls(MARAUDERS, 1),
    // The Marauders could attack this turn: they stay home.
    advance_to(3, TurnStep::BeginningOfCombat),
    ME.passes(),
    ME.done_attacking(),
    advance_to(5, TurnStep::Upkeep),
    Resolve,
    stack(1),
    Resolve,
    ME.has(Zone::Graveyard, MARAUDERS, 1),
    ME.targets_player(THEM),
    Resolve,
    THEM.life(18),
])];
