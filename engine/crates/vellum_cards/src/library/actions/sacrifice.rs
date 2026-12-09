//! Choosing one permanent per type before sacrificing the rest (CR 701.21a).

use vellum_engine::{DecisionKind, Zone};
use vellum_scenario::{P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM};

use crate::{names, props};

pub const KEEP_BY_TYPE: &[Scenario] = &[
    Scenario::new("Both players choose which creature survives Cataclysm")
        .battlefield(
            P0,
            &[
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
                props::ARTIFACT.card,
                props::VANILLA.card,
                props::FLIER.card,
            ],
        )
        .battlefield(
            P1,
            &[
                names::ISLAND,
                props::VANILLA.card,
                props::FLIER.card,
                props::PLANESWALKER.card,
            ],
        )
        .hand(P0, &[names::CATACLYSM])
        .actions(&[
            ME.casts(names::CATACLYSM),
            Resolve,
            ME.chooses(DecisionKind::ChooseObject, props::VANILLA.card),
            THEM.chooses(DecisionKind::ChooseObject, props::FLIER.card),
            ME.has(Zone::Battlefield, props::VANILLA.card, 1),
            ME.has(Zone::Battlefield, props::ARTIFACT.card, 1),
            ME.has(Zone::Battlefield, names::PLAINS, 1),
            ME.has(Zone::Graveyard, props::FLIER.card, 1),
            THEM.has(Zone::Battlefield, props::FLIER.card, 1),
            THEM.has(Zone::Battlefield, names::ISLAND, 1),
            THEM.has(Zone::Graveyard, props::VANILLA.card, 1),
            THEM.has(Zone::Graveyard, props::PLANESWALKER.card, 1),
        ]),
    Scenario::new("An artifact creature can fill either or both Cataclysm choices")
        .battlefield(
            P0,
            &[
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
                props::COLORLESS_CREATURE.card,
                props::ARTIFACT.card,
                props::VANILLA.card,
            ],
        )
        .battlefield(
            P1,
            &[
                names::ISLAND,
                props::COLORLESS_CREATURE.card,
                props::ARTIFACT.card,
                props::FLIER.card,
            ],
        )
        .hand(P0, &[names::CATACLYSM])
        .actions(&[
            ME.casts(names::CATACLYSM),
            Resolve,
            ME.chooses(DecisionKind::ChooseObject, props::COLORLESS_CREATURE.card),
            ME.chooses(DecisionKind::ChooseObject, props::COLORLESS_CREATURE.card),
            THEM.chooses(DecisionKind::ChooseObject, props::COLORLESS_CREATURE.card),
            THEM.chooses(DecisionKind::ChooseObject, props::FLIER.card),
            ME.has(Zone::Battlefield, props::COLORLESS_CREATURE.card, 1),
            ME.has(Zone::Graveyard, props::VANILLA.card, 1),
            ME.has(Zone::Graveyard, props::ARTIFACT.card, 1),
            THEM.has(Zone::Battlefield, props::COLORLESS_CREATURE.card, 1),
            THEM.has(Zone::Battlefield, props::FLIER.card, 1),
            THEM.has(Zone::Graveyard, props::ARTIFACT.card, 1),
        ]),
];
