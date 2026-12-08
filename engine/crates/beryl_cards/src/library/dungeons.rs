//! A generic venture chooses the dungeon it enters (CR 701.49a).

use beryl_card::{Castings, FaceIx};
use beryl_engine::state::CounterKind;
use beryl_engine::{DecisionKind, TurnStep, Zone};
use beryl_scenario::{Action, P0, P1, Pick, Scenario};
use beryl_scenario_types::{ME, Resolve, THEM, advance_to};

use crate::{names, props};

const ACERERAK: &str = names::ACERERAK_THE_ARCHLICH;

const CAST: Action = ME.casts(ACERERAK);

const fn choose(name: &'static str) -> Action {
    ME.answers(DecisionKind::Mode, Pick::Named { name })
}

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

pub const TOMB: &[Scenario] = &[
    TOMB_ENTRY.interaction(&[ACERERAK]),
    Scenario::new("Oubliette discards a card and sacrifices three different permanents")
        .battlefield(
            P0,
            &[
                names::SWAMP,
                names::SWAMP,
                names::SWAMP,
                names::SWAMP,
                names::SWAMP,
                names::SWAMP,
                names::FOREST,
                props::ARTIFACT.card,
                props::VANILLA.card,
            ],
        )
        .battlefield(P1, &[names::SWAMP, props::ARTIFACT.card, props::FLIER.card])
        .hand(P0, &[ACERERAK, names::ISLAND])
        .hand(P1, &[names::ISLAND])
        .interaction(&[ACERERAK])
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
            ME.casts(ACERERAK),
            Resolve,
            Resolve,
            ME.answers(DecisionKind::Mode, Pick::Named { name: "Oubliette" }),
            Resolve,
            ME.picks(ACERERAK),
            ME.picks(props::VANILLA.card),
            ME.picks(props::ARTIFACT.card),
            ME.picks(names::FOREST),
            ME.has(Zone::Graveyard, ACERERAK, 1),
            ME.has(Zone::Graveyard, props::VANILLA.card, 1),
            ME.has(Zone::Graveyard, props::ARTIFACT.card, 1),
            ME.has(Zone::Graveyard, names::FOREST, 1),
            THEM.has(Zone::Hand, names::ISLAND, 1),
            THEM.controls(props::FLIER.card, 1),
        ]),
    Scenario::new("Veils of Fear and Sandfall Cell lead to the Atropal and let Acererak stay")
        .battlefield(P0, &[names::SWAMP; 15])
        .battlefield(P1, &[props::VANILLA.card, names::BLOOD_ARTIST])
        .hand(P0, &[ACERERAK, names::ISLAND])
        .hand(P1, &[names::ISLAND])
        .library(P0, &[names::ISLAND; 3])
        .interaction(&[ACERERAK, names::BLOOD_ARTIST])
        .actions(&[
            CAST,
            Resolve,
            Resolve,
            choose(names::TOMB_OF_ANNIHILATION),
            Resolve,
            CAST,
            Resolve,
            Resolve,
            choose("Veils of Fear"),
            Resolve,
            ME.no(),
            THEM.no(),
            CAST,
            Resolve,
            Resolve,
            Resolve,
            ME.no(),
            THEM.no(),
            CAST,
            Resolve,
            Resolve,
            Resolve,
            CAST,
            Resolve,
            ME.controls("The Atropal", 1),
            ME.controls(ACERERAK, 1),
            ME.life(15),
            THEM.life(15),
        ]),
];

pub const MINE: &[Scenario] = &[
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
    Scenario::new("Goblin Lair and Storeroom leave a Goblin and put a counter on a creature")
        .battlefield(P0, &[names::SWAMP; 12])
        .battlefield(P1, &[props::VANILLA.card])
        .hand(P0, &[ACERERAK])
        .library(P0, &[names::ISLAND; 4])
        .interaction(&[ACERERAK])
        .actions(&[
            CAST,
            Resolve,
            Resolve,
            choose(names::LOST_MINE_OF_PHANDELVER),
            Resolve,
            ME.done_picking(),
            CAST,
            Resolve,
            Resolve,
            choose("Goblin Lair"),
            Resolve,
            CAST,
            Resolve,
            Resolve,
            choose("Storeroom"),
            ME.targets(props::VANILLA.card),
            Resolve,
            CAST,
            Resolve,
            Resolve,
            Resolve,
            ME.controls("Goblin Token", 1),
            THEM.counters(props::VANILLA.card, CounterKind::PlusOne, 1),
            ME.has(Zone::Hand, names::ISLAND, 1),
        ]),
    Scenario::new("Mine Tunnels and Fungi Cavern make a Treasure and shrink a creature")
        .battlefield(P0, &[names::SWAMP; 9])
        .battlefield(P1, &[props::VANILLA.card, props::FLIER.card])
        .hand(P0, &[ACERERAK, names::MOTHER_OF_RUNES])
        .library(P0, &[names::ISLAND; 4])
        .interaction(&[ACERERAK, names::MOTHER_OF_RUNES])
        .actions(&[
            CAST,
            Resolve,
            Resolve,
            choose(names::LOST_MINE_OF_PHANDELVER),
            Resolve,
            ME.done_picking(),
            CAST,
            Resolve,
            Resolve,
            choose("Mine Tunnels"),
            Resolve,
            CAST,
            Resolve,
            Resolve,
            choose("Fungi Cavern"),
            ME.targets(props::VANILLA.card),
            Resolve,
            ME.controls("Treasure Token", 1),
            THEM.pt(props::VANILLA.card, -2, 1),
            ME.casts(names::MOTHER_OF_RUNES),
            Resolve,
            ME.controls(names::MOTHER_OF_RUNES, 1),
        ]),
    Scenario::new("Dark Pool drains the opponent before Temple of Dumathoin draws a card")
        .battlefield(P0, &[names::SWAMP; 12])
        .battlefield(P1, &[props::VANILLA.card])
        .hand(P0, &[ACERERAK])
        .library(P0, &[names::ISLAND; 4])
        .interaction(&[ACERERAK])
        .actions(&[
            CAST,
            Resolve,
            Resolve,
            choose(names::LOST_MINE_OF_PHANDELVER),
            Resolve,
            ME.done_picking(),
            CAST,
            Resolve,
            Resolve,
            choose("Mine Tunnels"),
            Resolve,
            CAST,
            Resolve,
            Resolve,
            choose("Dark Pool"),
            Resolve,
            CAST,
            Resolve,
            Resolve,
            Resolve,
            ME.life(21),
            THEM.life(19),
            ME.has(Zone::Hand, names::ISLAND, 1),
        ]),
];

pub const MAD_MAGE: &[Scenario] = &[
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
    Scenario::new("Goblin Bazaar and Runestone Caverns make a Treasure and exile two cards")
        .battlefield(P0, &[names::SWAMP; 15])
        .battlefield(P1, &[props::VANILLA.card])
        .hand(P0, &[ACERERAK, names::MOTHER_OF_RUNES])
        .library(
            P0,
            &[names::PLAINS, names::FOREST, names::ISLAND, names::ISLAND],
        )
        .interaction(&[ACERERAK, names::MOTHER_OF_RUNES])
        .actions(&[
            CAST,
            Resolve,
            Resolve,
            choose(names::DUNGEON_OF_THE_MAD_MAGE),
            Resolve,
            CAST,
            Resolve,
            Resolve,
            Resolve,
            ME.done_picking(),
            CAST,
            Resolve,
            Resolve,
            choose("Goblin Bazaar"),
            Resolve,
            CAST,
            Resolve,
            Resolve,
            Resolve,
            ME.done_picking(),
            ME.picks(names::PLAINS),
            CAST,
            Resolve,
            Resolve,
            choose("Runestone Caverns"),
            Resolve,
            ME.controls("Treasure Token", 1),
            ME.has(Zone::Exile, names::PLAINS, 1),
            ME.has(Zone::Exile, names::FOREST, 1),
            ME.casts(names::MOTHER_OF_RUNES),
            Resolve,
            ME.controls(names::MOTHER_OF_RUNES, 1),
            ME.plays(names::PLAINS),
            ME.controls(names::PLAINS, 1),
        ]),
    Scenario::new("Twisted Caverns and Muiral's Graveyard lead to the Mad Wizard's Lair")
        .battlefield(P0, &[names::SWAMP; 21])
        .battlefield(P1, &[props::VANILLA.card, props::FLIER.card])
        .hand(P0, &[ACERERAK])
        .library(
            P0,
            &[
                names::PLAINS,
                names::ISLAND,
                props::VANILLA.card,
                names::ISLAND,
                names::ISLAND,
            ],
        )
        .interaction(&[ACERERAK])
        .actions(&[
            CAST,
            Resolve,
            Resolve,
            choose(names::DUNGEON_OF_THE_MAD_MAGE),
            Resolve,
            CAST,
            Resolve,
            Resolve,
            Resolve,
            ME.done_picking(),
            CAST,
            Resolve,
            Resolve,
            choose("Twisted Caverns"),
            ME.targets(props::VANILLA.card),
            Resolve,
            CAST,
            Resolve,
            Resolve,
            Resolve,
            ME.done_picking(),
            ME.picks(names::PLAINS),
            CAST,
            Resolve,
            Resolve,
            choose("Muiral's Graveyard"),
            Resolve,
            CAST,
            Resolve,
            Resolve,
            Resolve,
            ME.done_picking(),
            ME.picks(names::PLAINS),
            ME.picks(names::ISLAND),
            CAST,
            Resolve,
            Resolve,
            Resolve,
            ME.answers(
                DecisionKind::CastOffer,
                Pick::Cast {
                    card: props::VANILLA.card,
                    face: FaceIx::FRONT,
                    costs: Castings::NONE,
                },
            ),
            Resolve,
            ME.controls("Skeleton Token", 2),
            ME.controls(props::VANILLA.card, 1),
            ME.has(Zone::Hand, names::ISLAND, 1),
            ME.has(Zone::Hand, names::PLAINS, 1),
        ]),
];
