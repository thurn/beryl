//! Manifest and cloak ([CR 701.40](https://yawgatog.com/resources/magic-rules/#R70140),
//! [CR 701.58](https://yawgatog.com/resources/magic-rules/#R70158)), played with Ransom Note's
//! "Cloak the top card of your library."

use vellum_engine::{DecisionKind, Zone};
use vellum_scenario::{Action, P0, P1, Pick, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM};

use crate::{names, props};

const NOTE: &str = names::RANSOM_NOTE;
const BEARS: &str = props::GREEN_CREATURE.card;

/// A cloaked card is a 2/2 with ward {2} ([CR 701.58a](https://yawgatog.com/resources/magic-rules/#R70158a)),
/// and a cloaked creature card is turned face up for its mana cost
/// ([CR 701.58b](https://yawgatog.com/resources/magic-rules/#R70158b)), after which it has no ward.
pub const SCENARIOS: &[Scenario] = &[
    Scenario::new("A cloaked card has ward {2}, which counters an unpaid bolt")
        .interaction(&[names::LIGHTNING_BOLT])
        .battlefield(P0, &[NOTE, names::FOREST, names::FOREST])
        .library(P0, &[BEARS, names::FOREST])
        .hand(P1, &[names::LIGHTNING_BOLT])
        .battlefield(P1, &[names::MOUNTAIN])
        .actions(&[
            ME.activates(NOTE, 1),
            ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
            Resolve,
            ME.face_down(BEARS, 1),
            ME.passes(),
            THEM.casts(names::LIGHTNING_BOLT),
            THEM.targets(BEARS),
            THEM.has(Zone::Graveyard, names::LIGHTNING_BOLT, 1),
            ME.face_down(BEARS, 1),
        ]),
    Scenario::new("A cloaked creature card turns face up for its mana cost")
        .battlefield(
            P0,
            &[
                NOTE,
                names::FOREST,
                names::FOREST,
                names::FOREST,
                names::FOREST,
            ],
        )
        .library(P0, &[BEARS, names::FOREST])
        .actions(&[
            ME.activates(NOTE, 1),
            ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
            Resolve,
            Action::TurnFaceUp {
                player: P0,
                card: BEARS,
            },
            ME.face_down(BEARS, 0),
            ME.controls(BEARS, 1),
        ]),
];
