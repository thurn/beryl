//! Evolve ([CR 702.100a](https://yawgatog.com/resources/magic-rules/#R702100a)): "Whenever a
//! creature you control enters, if that creature's power is greater than this creature's power
//! and/or that creature's toughness is greater than this creature's toughness, put a +1/+1
//! counter on this creature." With the cost "remove two +1/+1 counters from this creature".

use vellum_engine::state::CounterKind;
use vellum_scenario::{P0, Scenario};
use vellum_scenario_types::{ME, Resolve, stack};

use crate::names;

/// The card these scenarios play: a 1/1 with evolve and "Remove two +1/+1 counters from this
/// creature: Regenerate it."
pub const EXPERIMENT: &str = names::EXPERIMENT_ONE;

/// Experiment One entering does not evolve itself, since it is no greater than itself. A 2/2
/// and then a 3/3 each evolve it, and a 1/1 that is greater in neither power nor toughness
/// does not trigger it at all. Its two counters then pay for a regeneration shield, which
/// saves it from Lightning Bolt: it stays, tapped, a 1/1 again.
pub const SCENARIOS: &[Scenario] = &[Scenario::new(
    "Experiment One evolves for greater creatures and removes two counters to regenerate",
)
.interaction(&[
    names::CENTAUR_COURSER,
    names::LLANOWAR_ELVES,
    names::LIGHTNING_BOLT,
])
.battlefield(
    P0,
    &[
        names::FOREST,
        names::FOREST,
        names::FOREST,
        names::FOREST,
        names::FOREST,
        names::FOREST,
        names::FOREST,
        names::MOUNTAIN,
    ],
)
.hand(
    P0,
    &[
        EXPERIMENT,
        names::GRIZZLY_BEARS,
        names::CENTAUR_COURSER,
        names::LLANOWAR_ELVES,
        names::LIGHTNING_BOLT,
    ],
)
.actions(&[
    ME.casts(EXPERIMENT),
    Resolve,
    stack(0),
    ME.casts(names::GRIZZLY_BEARS),
    Resolve,
    stack(1),
    Resolve,
    ME.counters(EXPERIMENT, CounterKind::PlusOne, 1),
    ME.pt(EXPERIMENT, 2, 2),
    ME.casts(names::CENTAUR_COURSER),
    Resolve,
    Resolve,
    ME.counters(EXPERIMENT, CounterKind::PlusOne, 2),
    ME.pt(EXPERIMENT, 3, 3),
    ME.casts(names::LLANOWAR_ELVES),
    Resolve,
    stack(0),
    ME.counters(EXPERIMENT, CounterKind::PlusOne, 2),
    ME.activates(EXPERIMENT, 1),
    ME.counters(EXPERIMENT, CounterKind::PlusOne, 0),
    Resolve,
    ME.pt(EXPERIMENT, 1, 1),
    ME.casts(names::LIGHTNING_BOLT),
    ME.targets(EXPERIMENT),
    Resolve,
    ME.controls(EXPERIMENT, 1),
    ME.tapped(EXPERIMENT, 1),
])];
