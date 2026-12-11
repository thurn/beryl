//! Counters put on a permanent ([CR 122.6](https://yawgatog.com/resources/magic-rules/#R1226))
//! and adapt ([CR 701.46](https://yawgatog.com/resources/magic-rules/#R70146)).

use vellum_engine::TurnStep;
use vellum_engine::state::CounterKind;
use vellum_scenario::{P0, P1, Permanent, Scenario};

use vellum_scenario_types::{ME, Resolve, THEM, advance_to};

use crate::{names, props};

const SHARK: &str = names::SHARKTOCRAB;
const CREATURE: &str = props::GREEN_CREATURE.card;

/// Sharktocrab adapts, which puts a +1/+1 counter on it ([CR 701.46a]): "If this permanent
/// has no +1/+1 counters on it, put N +1/+1 counters on it." That triggers its "whenever one
/// or more +1/+1 counters are put on this creature", which taps the opponent's creature, and
/// the creature, already tapped, stays tapped through its controller's next untap step (the
/// card's ruling).
///
/// [CR 701.46a]: https://yawgatog.com/resources/magic-rules/#R70146a
pub const COUNTERS_PUT: &[Scenario] = &[Scenario::new(
    "Sharktocrab adapts and its tapped target stays tapped through its next untap step",
)
.at(1, P0, TurnStep::PrecombatMain)
.battlefield(
    P0,
    &[
        SHARK,
        names::FOREST,
        names::FOREST,
        names::ISLAND,
        names::ISLAND,
    ],
)
.permanents(P1, &[Permanent::new(CREATURE).tapped()])
.library(P0, &[names::ISLAND, names::ISLAND])
.library(P1, &[names::ISLAND, names::ISLAND])
.actions(&[
    ME.activates(SHARK, 0),
    Resolve,
    ME.counters(SHARK, CounterKind::PlusOne, 1),
    Resolve,
    THEM.tapped(CREATURE, 1),
    ME.passes(),
    ME.done_attacking(),
    advance_to(2, TurnStep::Upkeep),
    THEM.tapped(CREATURE, 1),
])];
