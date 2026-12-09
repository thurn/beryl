//! Boards that show an upkeep payment: a trigger on every creature, and cumulative upkeep.

use vellum_card_names::names::{
    GLACIAL_CHASM, GRIZZLY_BEARS, HILL_GIANT, ISLAND, THE_TABERNACLE_AT_PENDRELL_VALE,
};
use vellum_engine::TurnStep;
use vellum_engine::state::CounterKind;
use vellum_scenario::{Action, P0, P1, Permanent, Scenario};

use super::shorthand::{ISLAND_, LANDS};

/// The Tabernacle at Pendrell Vale over six creatures in two sets of three alike, so each
/// set's triggers are identical, with two Islands to pay for two of them. The human's upkeep
/// is next.
const TABERNACLE: Scenario = Scenario::new("upkeep-tabernacle")
    .at(2, P1, TurnStep::End)
    .permanents(
        P0,
        &[
            Permanent::new(THE_TABERNACLE_AT_PENDRELL_VALE),
            Permanent::new(HILL_GIANT),
            Permanent::new(HILL_GIANT),
            Permanent::new(HILL_GIANT),
            Permanent::new(GRIZZLY_BEARS),
            Permanent::new(GRIZZLY_BEARS),
            Permanent::new(GRIZZLY_BEARS),
            ISLAND_,
            ISLAND_,
        ],
    )
    .library(P0, LANDS)
    .permanents(P1, &[ISLAND_])
    .library(P1, LANDS)
    .actions(&[Action::AdvanceTo {
        turn: 3,
        step: TurnStep::Upkeep,
    }]);

/// Glacial Chasm with one age counter: at the human's upkeep it gets a second, so the
/// question asks for four life.
const CHASM: Scenario = Scenario::new("upkeep-chasm")
    .at(2, P1, TurnStep::End)
    .permanents(
        P0,
        &[
            Permanent::new(GLACIAL_CHASM).counters(CounterKind::Age, 1),
            Permanent::new(ISLAND),
            Permanent::new(HILL_GIANT),
        ],
    )
    .library(P0, LANDS)
    .permanents(P1, &[ISLAND_])
    .library(P1, LANDS)
    .actions(&[Action::AdvanceTo {
        turn: 3,
        step: TurnStep::Upkeep,
    }]);

/// Boards that show an upkeep payment.
pub(super) const UPKEEP: &[Scenario] = &[TABERNACLE, CHASM];
