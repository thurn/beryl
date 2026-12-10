//! Connive ([CR 701.50](https://yawgatog.com/resources/magic-rules/#R70150)).

use vellum_engine::state::CounterKind;
use vellum_engine::{TurnStep, Zone};
use vellum_scenario::{P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, advance_to};

use crate::{names, props};

const SHREDDER: &str = names::LEDGER_SHREDDER;
const BOLT: &str = names::LIGHTNING_BOLT;

/// A conniving creature gets a +1/+1 counter only for a nonland card discarded
/// ([CR 701.50a](https://yawgatog.com/resources/magic-rules/#R70150a)): "that permanent's
/// controller draws a card, then discards a card. If a nonland card is discarded this way,
/// that player puts a +1/+1 counter on the conniving permanent." Ledger Shredder connives for
/// each player's second spell of a turn: the opponent's in their turn, then its controller's
/// in the next.
pub const SCENARIOS: &[Scenario] = &[Scenario::new(
    "Ledger Shredder gets a counter for a nonland card discarded and none for a land",
)
.interaction(&[BOLT])
.at(2, P1, TurnStep::PrecombatMain)
.battlefield(P0, &[SHREDDER, names::MOUNTAIN, names::MOUNTAIN])
.hand(P0, &[BOLT, BOLT, props::VANILLA.card, names::MOUNTAIN])
.library(
    P0,
    &[names::ISLAND, names::ISLAND, names::ISLAND, names::ISLAND],
)
.battlefield(P1, &[names::MOUNTAIN, names::MOUNTAIN])
.hand(P1, &[BOLT, BOLT])
.library(P1, &[names::ISLAND, names::ISLAND])
.actions(&[
    THEM.casts(BOLT),
    THEM.targets_player(ME),
    Resolve,
    THEM.casts(BOLT),
    THEM.targets_player(ME),
    // Ledger Shredder's trigger resolves before the second Lightning Bolt.
    Resolve,
    ME.picks(props::VANILLA.card),
    ME.counters(SHREDDER, CounterKind::PlusOne, 1),
    Resolve,
    ME.life(14),
    advance_to(3, TurnStep::PrecombatMain),
    ME.casts(BOLT),
    ME.targets_player(THEM),
    Resolve,
    ME.casts(BOLT),
    ME.targets_player(THEM),
    Resolve,
    ME.picks(names::ISLAND),
    ME.has(Zone::Graveyard, names::ISLAND, 1),
    ME.counters(SHREDDER, CounterKind::PlusOne, 1),
    Resolve,
    THEM.life(14),
])];
