//! Ward (CR 702.21a) counters an opponent's spell or ability that targets the permanent unless
//! that player pays the ward cost, and ignores its controller's own.

use vellum_scenario::prelude::{ME, P0, P1, Resolve, Scenario, THEM, TurnStep, Zone, stack};

use crate::{names, props};

pub const KAPPA: &str = names::KAPPA_CANNONEER;

/// The opponent's main phase, Kappa Cannoneer on its controller's side and `islands` for the
/// opponent, who holds a removal spell.
const fn facing(name: &'static str, islands: &'static [&'static str]) -> Scenario {
    Scenario::new(name)
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[KAPPA])
        .battlefield(P1, islands)
        .hand(P1, &[props::REMOVAL.card])
}

pub const SCENARIOS: &[Scenario] = &[
    facing(
        "Paying ward {4} lets the removal spell resolve",
        &[names::ISLAND; 7],
    )
    .actions(&[
        THEM.casts(props::REMOVAL.card),
        stack(2),
        Resolve,
        THEM.yes(),
        stack(1),
        Resolve,
        ME.has(Zone::Hand, KAPPA, 1),
    ]),
    facing(
        "Declining to pay ward {4} counters the removal spell",
        &[names::ISLAND; 7],
    )
    .actions(&[
        THEM.casts(props::REMOVAL.card),
        stack(2),
        Resolve,
        THEM.no(),
        stack(0),
        THEM.has(Zone::Graveyard, props::REMOVAL.card, 1),
        ME.controls(KAPPA, 1),
    ]),
    facing(
        "Ward counters the removal spell of a player who can't pay {4}",
        &[names::ISLAND; 3],
    )
    .actions(&[
        THEM.casts(props::REMOVAL.card),
        stack(2),
        Resolve,
        stack(0),
        THEM.has(Zone::Graveyard, props::REMOVAL.card, 1),
        ME.controls(KAPPA, 1),
    ]),
    Scenario::new("Ward counters an opponent's planeswalker ability")
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[KAPPA])
        .battlefield(P1, &[props::PLANESWALKER.card])
        .actions(&[
            THEM.activates(props::PLANESWALKER.card, 2),
            stack(2),
            Resolve,
            stack(0),
            ME.controls(KAPPA, 1),
        ]),
    Scenario::new("Its controller's own pump spell does not trigger ward")
        .interaction(&[names::GIANT_GROWTH])
        .battlefield(P0, &[KAPPA, names::FOREST])
        .hand(P0, &[names::GIANT_GROWTH])
        .actions(&[
            ME.casts(names::GIANT_GROWTH),
            stack(1),
            Resolve,
            ME.pt(KAPPA, 7, 7),
        ]),
];
