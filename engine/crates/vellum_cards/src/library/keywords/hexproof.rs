//! Hexproof from a color (CR 702.11d) reads the color of an opponent's spell.

use vellum_scenario::prelude::{DecisionKind, ME, P0, P1, Resolve, Scenario, THEM, Zone};

use crate::{names, props};

pub const KNIGHT: &str = names::KNIGHT_OF_GRACE;

pub const SCENARIOS: &[Scenario] = &[
    Scenario::new("Snuff Out can target two other creatures but not Knight of Grace")
        .interaction(&[names::SNUFF_OUT])
        .battlefield(P0, &[names::SWAMP; 4])
        .battlefield(
            P1,
            &[KNIGHT, props::VANILLA.card, props::GREEN_CREATURE.card],
        )
        .hand(P0, &[names::SNUFF_OUT])
        .actions(&[
            ME.casts(names::SNUFF_OUT),
            ME.deciding(DecisionKind::Target, 2),
            ME.targets(props::VANILLA.card),
            Resolve,
            THEM.has(Zone::Graveyard, props::VANILLA.card, 1),
            THEM.controls(KNIGHT, 1),
        ]),
    Scenario::new("Knight of Grace gets one extra power from multiple black permanents")
        .interaction(&[names::DRUDGE_SKELETONS])
        .battlefield(P0, &[KNIGHT])
        .battlefield(P1, &[names::DRUDGE_SKELETONS; 2])
        .actions(&[ME.pt(KNIGHT, 3, 2)]),
    Scenario::new("Knight of Grace has printed power when no permanent is black")
        .battlefield(P0, &[KNIGHT])
        .actions(&[ME.pt(KNIGHT, 2, 2)]),
];
