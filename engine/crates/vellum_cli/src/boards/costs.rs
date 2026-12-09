//! Boards for conditional alternative costs, Channel, named spell costs and Revolt.

use vellum_card_names::names::{
    ADELINE_RESPLENDENT_CATHAR, BRAINSTORM, COUNTERSPELL, DISRUPTOR_FLUTE, ELDRAZI_OBLIGATOR,
    ELITE_SPELLBINDER, FATAL_PUSH, FORCE_OF_NEGATION, FOREST, ISLAND, JACE_VRYNS_PRODIGY,
    MALCOLM_ALLURING_SCOUNDREL, MOUNTAIN, ONCE_UPON_A_TIME, OTAWARA_SOARING_CITY, PLAINS,
    SNUFF_OUT, STOCK_UP, STRIP_MINE, SWAMP, WASTESCAPE_BATTLEMAGE,
};
use vellum_engine::{DecisionKind, Seat, TurnStep};
use vellum_scenario::{Action, P0, P1, Permanent, Scenario};

use super::shorthand::{LANDS, choose};

/// Both seats can cast an instant. Force of Negation can exile a card only on the other turn.
const fn force(name: &'static str, active: Seat) -> Scenario {
    const CAST: &[Action] = &[Action::cast(P1, BRAINSTORM)];
    Scenario::new(name)
        .at(3, active, TurnStep::PrecombatMain)
        .hand(P0, &[FORCE_OF_NEGATION, COUNTERSPELL])
        .battlefield(P0, &[ISLAND; 3])
        .hand(P1, &[BRAINSTORM])
        .battlefield(P1, &[ISLAND])
        .library(P0, LANDS)
        .library(P1, LANDS)
        .actions(CAST)
}

/// The three legendary creatures reduce Otawara's activation to {U}.
const fn channel(name: &'static str) -> Scenario {
    Scenario::new(name)
        .at(3, P0, TurnStep::PrecombatMain)
        .hand(P0, &[OTAWARA_SOARING_CITY])
        .battlefield(
            P0,
            &[
                ISLAND,
                ADELINE_RESPLENDENT_CATHAR,
                JACE_VRYNS_PRODIGY,
                MALCOLM_ALLURING_SCOUNDREL,
            ],
        )
        .battlefield(P1, &[ELITE_SPELLBINDER, ISLAND])
        .hand(P1, &[BRAINSTORM])
        .library(P0, LANDS)
        .library(P1, LANDS)
}

const fn flute(name: &'static str) -> Scenario {
    Scenario::new(name)
        .at(3, P0, TurnStep::PrecombatMain)
        .hand(P0, &[DISRUPTOR_FLUTE])
        .battlefield(P0, &[ISLAND; 2])
        .hand(P1, &[BRAINSTORM])
        .battlefield(P1, &[ISLAND; 4])
        .library(P0, LANDS)
        .library(P1, LANDS)
}

pub(super) const COSTS: &[Scenario] = &[
    force("ways-force-of-negation", P1),
    force("ways-force-of-negation-own-turn", P0),
    force("pitch-force-of-negation", P1).hand(P0, &[FORCE_OF_NEGATION, COUNTERSPELL, STOCK_UP]),
    Scenario::new("ways-once-upon-a-time")
        .at(3, P0, TurnStep::PrecombatMain)
        .hand(P0, &[ONCE_UPON_A_TIME])
        .battlefield(P0, &[FOREST; 2])
        .library(P0, LANDS)
        .library(P1, LANDS),
    Scenario::new("ways-snuff-out")
        .at(3, P0, TurnStep::PrecombatMain)
        .hand(P0, &[SNUFF_OUT])
        .battlefield(P0, &[SWAMP; 4])
        .battlefield(P1, &[ELITE_SPELLBINDER])
        .library(P0, LANDS)
        .library(P1, LANDS),
    channel("ways-channel-reduced"),
    channel("channel-reduced-theirs").actions(&[
        Action::activate(P0, OTAWARA_SOARING_CITY, 1),
        choose(P0, DecisionKind::Target, ELITE_SPELLBINDER),
    ]),
    flute("choice-disruptor-flute").actions(&[Action::cast(P0, DISRUPTOR_FLUTE)]),
    flute("named-spell-cost").actions(&[
        Action::cast(P0, DISRUPTOR_FLUTE),
        choose(P0, DecisionKind::ChooseObject, BRAINSTORM),
    ]),
    Scenario::new("ways-dual-kicker")
        .at(3, P0, TurnStep::PrecombatMain)
        .hand(P0, &[WASTESCAPE_BATTLEMAGE])
        .battlefield(P0, &[STRIP_MINE, STRIP_MINE, STRIP_MINE, FOREST, ISLAND])
        .battlefield(
            P1,
            &[ELITE_SPELLBINDER, JACE_VRYNS_PRODIGY, DISRUPTOR_FLUTE],
        )
        .library(P0, LANDS)
        .library(P1, LANDS),
    Scenario::new("choice-may-pay")
        .at(3, P0, TurnStep::PrecombatMain)
        .hand(P0, &[ELDRAZI_OBLIGATOR])
        .battlefield(
            P0,
            &[MOUNTAIN, STRIP_MINE, STRIP_MINE, STRIP_MINE, STRIP_MINE],
        )
        .permanents(P1, &[Permanent::new(ELITE_SPELLBINDER).tapped()])
        .library(P0, LANDS)
        .library(P1, LANDS)
        .actions(&[Action::cast(P0, ELDRAZI_OBLIGATOR)]),
    Scenario::new("revolt-fatal-push")
        .at(3, P0, TurnStep::PrecombatMain)
        .hand(P0, &[FATAL_PUSH])
        .battlefield(P0, &[SWAMP, STRIP_MINE])
        .hand(P1, &[BRAINSTORM])
        .battlefield(P1, &[ELITE_SPELLBINDER, JACE_VRYNS_PRODIGY, ISLAND, PLAINS])
        .library(P0, LANDS)
        .library(P1, LANDS)
        .actions(&[
            Action::activate(P0, STRIP_MINE, 1),
            choose(P0, DecisionKind::Target, PLAINS),
            Action::cast(P0, FATAL_PUSH),
            choose(P0, DecisionKind::Target, ELITE_SPELLBINDER),
        ]),
];
