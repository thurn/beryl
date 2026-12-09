//! Deathtouch destroys creatures even when the marked damage is less than their toughness
//! (CR 704.5h).

use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{Action, Assertion, P0, P1, Permanent, Pick, Scenario};

use crate::{names, props};

const RAT: &str = names::TYPHOID_RATS;
const BEAR: &str = props::GREEN_CREATURE.card;
const SENTINEL: &str = names::DARKSTEEL_SENTINEL;
const JACE: &str = names::JACE_VRYNS_PRODIGY;

pub const SCENARIOS: &[Scenario] = &[
    Scenario::new("A point of deathtouch damage destroys a 2/2 blocker")
        .battlefield(P0, &[RAT])
        .battlefield(P1, &[BEAR])
        .actions(&[
            Action::AdvanceTo {
                turn: 1,
                step: TurnStep::BeginningOfCombat,
            },
            Action::pass(P0),
            Action::choose(P0, DecisionKind::Attacker, RAT),
            Action::choose(P1, DecisionKind::Blocker, BEAR),
            Action::AdvanceTo {
                turn: 1,
                step: TurnStep::EndOfCombat,
            },
            Action::assert(Assertion::Count {
                player: P1,
                zone: Zone::Graveyard,
                card: Some(BEAR),
                count: 1,
            }),
        ]),
    Scenario::new("An indestructible 3/3 survives a point of deathtouch damage")
        .interaction(&[SENTINEL])
        .battlefield(P0, &[RAT])
        .battlefield(P1, &[SENTINEL])
        .actions(&[
            Action::AdvanceTo {
                turn: 1,
                step: TurnStep::BeginningOfCombat,
            },
            Action::pass(P0),
            Action::choose(P0, DecisionKind::Attacker, RAT),
            Action::choose(P1, DecisionKind::Blocker, SENTINEL),
            Action::AdvanceTo {
                turn: 1,
                step: TurnStep::EndOfCombat,
            },
            Action::assert(Assertion::Count {
                player: P1,
                zone: Zone::Battlefield,
                card: Some(SENTINEL),
                count: 1,
            }),
        ]),
    Scenario::new("Deathtouch does not destroy a blocker when power is zero or less")
        .interaction(&[JACE])
        .permanents(
            P0,
            &[Permanent::new(RAT), Permanent::new(JACE).transformed()],
        )
        .battlefield(P1, &[BEAR])
        .actions(&[
            Action::activate(P0, "Jace, Telepath Unbound", 0),
            Action::answer(P0, DecisionKind::TargetCount, Pick::Number { n: 1 }),
            Action::choose(P0, DecisionKind::Target, RAT),
            Action::Resolve,
            Action::AdvanceTo {
                turn: 1,
                step: TurnStep::BeginningOfCombat,
            },
            Action::pass(P0),
            Action::choose(P0, DecisionKind::Attacker, RAT),
            Action::choose(P1, DecisionKind::Blocker, BEAR),
            Action::AdvanceTo {
                turn: 1,
                step: TurnStep::EndOfCombat,
            },
            Action::assert(Assertion::Count {
                player: P1,
                zone: Zone::Battlefield,
                card: Some(BEAR),
                count: 1,
            }),
        ]),
];
