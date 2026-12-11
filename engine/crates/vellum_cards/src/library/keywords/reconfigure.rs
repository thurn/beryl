//! Reconfigure ([CR 702.151](https://yawgatog.com/resources/magic-rules/#R702151)).

use vellum_card::{CounterKind, Subtype, TurnStep, Zone};
use vellum_scenario::{P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, advance_to};

use crate::{names, props};

/// The card whose scenarios these are.
pub const SASH: &str = names::LION_SASH;
const BEAR: &str = props::VANILLA.card;

/// Reconfigure's two abilities ([CR 702.151a]) and the rule that an Equipment attached by one
/// isn't a creature ([CR 702.151b]): "Attaching an Equipment with reconfigure to another
/// creature causes the Equipment to stop being a creature until it becomes unattached from
/// that creature." Lion Sash grows from its {W} ability, reconfigures onto a 2/1 that attacks
/// as a 3/2, and unattaches in the second main phase, a creature again.
///
/// [CR 702.151a]: https://yawgatog.com/resources/magic-rules/#R702151a
/// [CR 702.151b]: https://yawgatog.com/resources/magic-rules/#R702151b
pub const SCENARIOS: &[Scenario] =
    &[
        Scenario::new("Lion Sash grows, reconfigures onto a creature that attacks, and unattaches")
            .battlefield(
                P0,
                &[
                    SASH,
                    BEAR,
                    names::PLAINS,
                    names::PLAINS,
                    names::PLAINS,
                    names::PLAINS,
                    names::PLAINS,
                ],
            )
            .graveyard(P1, &[names::PLAINS])
            .library(P0, &[names::PLAINS])
            .library(P1, &[names::PLAINS])
            .actions(&[
                ME.activates(SASH, 0),
                Resolve,
                THEM.has_cards(Zone::Graveyard, 0),
                ME.counters(SASH, CounterKind::PlusOne, 1),
                ME.pt(SASH, 2, 2),
                ME.activates(SASH, 2),
                Resolve,
                ME.creature(SASH, false),
                ME.has_subtype(SASH, Subtype::Cat, false),
                ME.pt(BEAR, 3, 2),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(BEAR),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(17),
                ME.can_activate(SASH, true),
                ME.activates(SASH, 3),
                Resolve,
                ME.creature(SASH, true),
                ME.has_subtype(SASH, Subtype::Cat, true),
                ME.pt(SASH, 2, 2),
                ME.pt(BEAR, 2, 1),
            ]),
    ];
