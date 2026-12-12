//! Emblems ([CR 114](https://yawgatog.com/resources/magic-rules/#R114)).

use vellum_engine::state::CounterKind;
use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{Action, Assertion, P0, P1, Permanent, Scenario};
use vellum_scenario_types::{ME, Resolve};

use crate::{names, props};

const TEFERI: &str = names::TEFERI_HERO_OF_DOMINARIA;

/// An emblem is its player's, not its source's
/// ([CR 114.2](https://yawgatog.com/resources/magic-rules/#R1142)): "The emblem is both owned
/// and controlled by that player." The planeswalker that made it is put into its owner's
/// graveyard with no loyalty left, and the emblem's ability triggers on that player's next
/// draw all the same.
pub const SCENARIOS: &[Scenario] =
    &[
        Scenario::new("An emblem's ability triggers after the permanent that made it is gone")
            .permanents(
                P0,
                &[Permanent::new(TEFERI).counters(CounterKind::Loyalty, 8)],
            )
            .library(P0, &[names::ISLAND, names::ISLAND])
            .permanents(
                P1,
                &[
                    Permanent::new(props::ARTIFACT.card),
                    Permanent::new(names::ISLAND),
                ],
            )
            .library(P1, &[names::ISLAND])
            .actions(&[
                Action::activate(P0, TEFERI, 2),
                Action::Resolve,
                Action::assert(Assertion::Count {
                    player: P0,
                    zone: Zone::Graveyard,
                    card: Some(TEFERI),
                    count: 1,
                }),
                Action::AdvanceTo {
                    turn: 3,
                    step: TurnStep::Upkeep,
                },
                Action::pass(P0),
                Action::choose(P0, DecisionKind::Target, props::ARTIFACT.card),
                Action::Resolve,
                Action::assert(Assertion::Count {
                    player: P1,
                    zone: Zone::Exile,
                    card: Some(props::ARTIFACT.card),
                    count: 1,
                }),
            ]),
    ];

const HUORN: &str = names::ENRAGED_HUORN;
const WURM: &str = names::CRAW_WURM;

/// The Ring tempts a player each time Enraged Huorn enters (CR 701.54a), and its emblem gains
/// its next ability each time (CR 701.54c): two temptations make the Ring-bearer, chosen both
/// times, loot as it attacks.
pub const RING_TEMPTS_TWICE: &[Scenario] =
    &[
        Scenario::new("The Ring tempts twice, and the Ring-bearer loots as it attacks")
            .battlefield(
                P0,
                &[
                    WURM,
                    names::FOREST,
                    names::FOREST,
                    names::FOREST,
                    names::FOREST,
                    names::FOREST,
                    names::FOREST,
                    names::FOREST,
                    names::FOREST,
                    names::FOREST,
                    names::FOREST,
                ],
            )
            .hand(P0, &[HUORN, HUORN])
            .library(P0, &[names::ISLAND, names::ISLAND])
            .actions(&[
                ME.casts(HUORN),
                Resolve,
                Resolve,
                Action::choose(P0, DecisionKind::ChooseObject, WURM),
                ME.ring_level(1),
                ME.casts(HUORN),
                Resolve,
                Resolve,
                Action::choose(P0, DecisionKind::ChooseObject, WURM),
                ME.ring_level(2),
                ME.ring_bearer(Some(WURM)),
                Action::AdvanceTo {
                    turn: 1,
                    step: TurnStep::BeginningOfCombat,
                },
                Action::pass(P0),
                ME.attacks_with(WURM),
                Resolve,
                ME.has(Zone::Graveyard, names::ISLAND, 1),
            ]),
    ];
