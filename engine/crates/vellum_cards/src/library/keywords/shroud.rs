//! Shroud (CR 702.18) on a creature complete from the card store.

use vellum_engine::card::{Castings, FaceIx};
use vellum_scenario::prelude::{Action, DecisionKind, ME, P0, P1, Resolve, Scenario, THEM, Zone};

use crate::{names, props};

const SHROUDED: &str = names::HUMBLE_BUDOKA;

pub const SCENARIOS: &[Scenario] = &[
    Scenario::new("Lightning Bolt can target either player but no creature with shroud")
        .interaction(&[names::LIGHTNING_BOLT])
        .battlefield(P0, &[names::MOUNTAIN])
        .battlefield(P1, &[SHROUDED])
        .hand(P0, &[names::LIGHTNING_BOLT])
        .actions(&[
            ME.casts(names::LIGHTNING_BOLT),
            ME.deciding(DecisionKind::Target, 2),
            ME.targets_player(THEM),
            Resolve,
            THEM.life(17),
            THEM.controls(SHROUDED, 1),
        ]),
    Scenario::new("An Aura spell cannot target its controller's creature with shroud")
        .interaction(&[names::CONTROL_MAGIC])
        .battlefield(
            P0,
            &[
                SHROUDED,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
            ],
        )
        .battlefield(P1, &[props::VANILLA.card, props::GREEN_CREATURE.card])
        .hand(P0, &[names::CONTROL_MAGIC])
        .actions(&[
            ME.casts(names::CONTROL_MAGIC),
            ME.deciding(DecisionKind::Target, 2),
            ME.targets(props::VANILLA.card),
            Resolve,
            ME.controls(props::VANILLA.card, 1),
            ME.controls(SHROUDED, 1),
        ]),
    Scenario::new("Overloaded Damn destroys a creature with shroud")
        .interaction(&[names::DAMN])
        .battlefield(P0, &[names::PLAINS; 4])
        .battlefield(P1, &[SHROUDED])
        .hand(P0, &[names::DAMN])
        .actions(&[
            Action::Cast {
                player: P0,
                card: names::DAMN,
                face: FaceIx::FRONT,
                costs: Castings::only(0),
            },
            Resolve,
            THEM.has(Zone::Graveyard, SHROUDED, 1),
        ]),
];
