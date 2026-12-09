//! Boards that show player designations, such as the city's blessing.

use vellum_card_names::names::{OCELOT_PRIDE, PLAINS};
use vellum_engine::TurnStep;
use vellum_scenario::{P0, P1, Scenario};

use super::shorthand::LANDS;

/// Ocelot Pride and nine lands: ten permanents, so its ascend gives their controller the
/// city's blessing.
const TEN: &[&str] = &[
    OCELOT_PRIDE,
    PLAINS,
    PLAINS,
    PLAINS,
    PLAINS,
    PLAINS,
    PLAINS,
    PLAINS,
    PLAINS,
    PLAINS,
];

/// Boards that show player designations.
pub(super) const DESIGNATIONS: &[Scenario] = &[
    // Each player controls ten permanents and Ocelot Pride, so both have the city's blessing
    // at once, and each has a badge of their own.
    Scenario::new("citys-blessing-both")
        .at(3, P0, TurnStep::PrecombatMain)
        .battlefield(P0, TEN)
        .battlefield(P1, TEN)
        .hand(P0, &[PLAINS])
        .library(P0, LANDS)
        .library(P1, LANDS),
];
