//! Gift ([CR 702.174a](https://yawgatog.com/resources/magic-rules/#R702174a)): "As an additional
//! cost to cast this spell, you may choose an opponent." On a permanent, "When this permanent
//! enters, if its gift cost was paid, [effect]" ([CR 702.174b]). Scrapshooter gives a card, and
//! its own enters trigger destroys an artifact or enchantment only if the gift was promised.
//!
//! [CR 702.174b]: https://yawgatog.com/resources/magic-rules/#R702174b

use vellum_card::{Castings, FaceIx};
use vellum_engine::Zone;
use vellum_scenario::{Action, P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM};

use crate::names;

const SHOOTER: &str = names::SCRAPSHOOTER;

/// Scrapshooter cast with its gift promised.
const PROMISED: Action = Action::Cast {
    player: P0,
    card: SHOOTER,
    face: FaceIx::FRONT,
    costs: Castings::only(0),
};

pub const SCENARIOS: &[Scenario] = &[
    Scenario::new("Scrapshooter with the gift promised gives a card and destroys an artifact")
        .interaction(&[names::MANA_CRYPT])
        .hand(P0, &[SHOOTER])
        .battlefield(P0, &[names::FOREST; 3])
        .battlefield(P1, &[names::MANA_CRYPT])
        .library(P0, &[names::FOREST])
        .library(P1, &[names::ISLAND])
        .actions(&[
            PROMISED,
            Resolve,
            Action::order_trigger(P0, SHOOTER, 1),
            Resolve,
            Resolve,
            ME.controls(SHOOTER, 1),
            THEM.has(Zone::Hand, names::ISLAND, 1),
            ME.has(Zone::Hand, names::FOREST, 0),
            THEM.controls(names::MANA_CRYPT, 0),
            THEM.has(Zone::Graveyard, names::MANA_CRYPT, 1),
        ]),
    Scenario::new("Scrapshooter cast without the gift does nothing as it enters")
        .interaction(&[names::MANA_CRYPT])
        .hand(P0, &[SHOOTER])
        .battlefield(P0, &[names::FOREST; 3])
        .battlefield(P1, &[names::MANA_CRYPT])
        .library(P1, &[names::ISLAND])
        .actions(&[
            ME.casts(SHOOTER),
            Resolve,
            ME.controls(SHOOTER, 1),
            THEM.has(Zone::Hand, names::ISLAND, 0),
            THEM.controls(names::MANA_CRYPT, 1),
        ]),
];
