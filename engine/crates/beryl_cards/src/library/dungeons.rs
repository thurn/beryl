//! A generic venture chooses the dungeon it enters (CR 701.49a).

use beryl_engine::{DecisionKind, TurnStep, Zone};
use beryl_scenario::{P0, P1, Pick, Scenario};
use beryl_scenario_types::{ME, Resolve, THEM, advance_to};

use crate::{names, props};

const ACERERAK: &str = names::ACERERAK_THE_ARCHLICH;

const TOMB_ENTRY: Scenario =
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
        ]);

pub const VENTURE: &[Scenario] = &[
    TOMB_ENTRY,
    Scenario::new("Acererak makes no Zombie when the defending player sacrifices a creature")
        .battlefield(P0, &[ACERERAK, props::FLIER.card])
        .battlefield(P1, &[props::VANILLA.card])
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

pub const TOMB: &[Scenario] = &[TOMB_ENTRY.interaction(&[ACERERAK])];

pub const MINE: &[Scenario] =
    &[
        Scenario::new("Cave Entrance scries the top card after entering Lost Mine of Phandelver")
            .battlefield(P0, &[names::SWAMP; 3])
            .library(P0, &[names::PLAINS, names::ISLAND])
            .hand(P0, &[ACERERAK])
            .interaction(&[ACERERAK])
            .actions(&[
                ME.casts(ACERERAK),
                Resolve,
                Resolve,
                ME.answers(
                    DecisionKind::Mode,
                    Pick::Named {
                        name: names::LOST_MINE_OF_PHANDELVER,
                    },
                ),
                Resolve,
                ME.picks_up_to(names::PLAINS),
                ME.library_top(&[names::ISLAND]),
            ]),
    ];

pub const MAD_MAGE: &[Scenario] =
    &[
        Scenario::new("Yawning Portal gains one life after entering Dungeon of the Mad Mage")
            .battlefield(P0, &[names::SWAMP; 3])
            .hand(P0, &[ACERERAK])
            .interaction(&[ACERERAK])
            .actions(&[
                ME.casts(ACERERAK),
                Resolve,
                Resolve,
                ME.answers(
                    DecisionKind::Mode,
                    Pick::Named {
                        name: names::DUNGEON_OF_THE_MAD_MAGE,
                    },
                ),
                Resolve,
                ME.life(21),
                THEM.life(20),
            ]),
    ];
