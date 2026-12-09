//! Encore ([CR 702.141a](https://yawgatog.com/resources/magic-rules/#R702141a)): "[Cost], Exile
//! this card from your graveyard: For each opponent, create a token that's a copy of this card
//! that attacks that opponent this turn if able. The tokens gain haste. Sacrifice them at the
//! beginning of the next end step. Activate only as a sorcery."

use vellum_engine::{TurnStep, Zone};
use vellum_scenario::{P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, advance_to};

use crate::names;

const TRACKER: &str = names::TROVE_TRACKER;

/// From the graveyard, encore exiles Trove Tracker and makes a hasty copy, which must attack the
/// turn it is made. It is sacrificed at the beginning of the end step, and its own dies trigger
/// draws a card.
pub const SCENARIOS: &[Scenario] =
    &[
        Scenario::new("Encore makes a hasty copy that attacks and is sacrificed at the end step")
            .graveyard(P0, &[TRACKER])
            .battlefield(
                P0,
                &[
                    names::ISLAND,
                    names::ISLAND,
                    names::ISLAND,
                    names::ISLAND,
                    names::ISLAND,
                    names::ISLAND,
                    names::ISLAND,
                ],
            )
            .library(P0, &[names::ISLAND])
            .library(P1, &[names::ISLAND])
            .actions(&[
                ME.activates(TRACKER, 1),
                Resolve,
                ME.has(Zone::Exile, TRACKER, 1),
                ME.has(Zone::Graveyard, TRACKER, 0),
                ME.controls(TRACKER, 1),
                // Attacking is the copy's one legal declaration, so nobody is asked.
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(18),
                ME.controls(TRACKER, 1),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.controls(TRACKER, 0),
                Resolve,
                ME.has(Zone::Hand, names::ISLAND, 1),
            ]),
    ];
