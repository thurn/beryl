//! A generic venture chooses the dungeon it enters (CR 701.49a).

use beryl_engine::{DecisionKind, TurnStep, Zone};
use beryl_scenario::{P0, Pick, Scenario};
use beryl_scenario_types::{ME, Resolve, THEM, advance_to};

use crate::{names, props};

const ACERERAK: &str = names::ACERERAK_THE_ARCHLICH;

pub const VENTURE: &[Scenario] = &[
    Scenario::new("Acererak returns to hand and chooses to enter Tomb of Annihilation")
        .battlefield(P0, &[names::SWAMP; 3])
        .hand(P0, &[ACERERAK])
        .actions(&[
            ME.casts(ACERERAK),
            Resolve,
            Resolve,
            ME.answers(
                DecisionKind::Mode,
                Pick::Named {
                    name: names::TOMB_OF_ANNIHILATION,
                },
            ),
            Resolve,
            ME.has(Zone::Hand, ACERERAK, 1),
            ME.life(19),
            THEM.life(19),
        ]),
    Scenario::new("Acererak makes no Zombie when the defending player sacrifices a creature")
        .battlefield(P0, &[ACERERAK, props::FLIER.card])
        .battlefield(beryl_scenario::P1, &[props::VANILLA.card])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(ACERERAK),
            ME.done_attacking(),
            Resolve,
            THEM.yes(),
            THEM.has(Zone::Graveyard, props::VANILLA.card, 1),
            ME.controls("Zombie Token", 0),
        ]),
];
