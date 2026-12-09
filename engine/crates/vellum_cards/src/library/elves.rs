//! Interactions among cards in the Legacy Badgermole Elves deck.

use vellum_engine::card::{Castings, FaceIx, Subtype};
use vellum_engine::{DecisionKind, Zone};
use vellum_scenario::{Action, P0, P1, Pick, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, stack};

use crate::{names, props};

const CUB: &str = names::BADGERMOLE_CUB;
const FOREST: &str = names::FOREST;
const SWAMP: &str = names::SWAMP;
const BAYOU: &str = names::BAYOU;
const HEATH: &str = names::WINDSWEPT_HEATH;
const CRADLE: &str = names::GAEAS_CRADLE;
const ARBOR: &str = names::DRYAD_ARBOR;
const MYSTIC: &str = names::ELVISH_MYSTIC;
const RANGER: &str = names::QUIRION_RANGER;
const LLANOWAR: &str = names::LLANOWAR_ELVES;
const SYMBIOTE: &str = names::WIREWOOD_SYMBIOTE;
const ZENITH: &str = names::GREEN_SUNS_ZENITH;
const ORDER: &str = names::NATURAL_ORDER;
const GRIST: &str = names::GRIST_THE_HUNGER_TIDE;
const SHEPHERD: &str = names::ALLOSAURUS_SHEPHERD;
const VIBRANCE: &str = names::VIBRANCE;
const OUPHE: &str = names::COLLECTOR_OUPHE;
const PETAL: &str = names::LOTUS_PETAL;
const SABERTOOTH: &str = names::TEMUR_SABERTOOTH;
const HOOF: &str = names::CRATERHOOF_BEHEMOTH;
const BOLT: &str = names::LIGHTNING_BOLT;
const BEAR: &str = props::GREEN_CREATURE.card;

/// Vibrance's evoke cost, the first of its two casting options.
const EVOKE: Action = Action::Cast {
    player: P0,
    card: VIBRANCE,
    face: FaceIx::FRONT,
    costs: Castings::only(0),
};

pub const ZENITH_FINDS_GRIST: &[Scenario] = &[
    Scenario::new("Green Sun's Zenith with X three finds Grist as a green Insect creature card")
        .interaction(&[ZENITH])
        .battlefield(P0, &[FOREST; 4])
        .hand(P0, &[ZENITH])
        .library(P0, &[GRIST])
        .actions(&[
            ME.casts(ZENITH),
            ME.x(3),
            Resolve,
            ME.picks_up_to(GRIST),
            ME.controls(GRIST, 1),
            ME.creature(GRIST, false),
            ME.has_loyalty(GRIST, 3),
            ME.has(Zone::Library, ZENITH, 1),
        ]),
    Scenario::new("Natural Order puts Grist onto the battlefield as a planeswalker")
        .interaction(&[ORDER])
        .battlefield(P0, &[BEAR, FOREST, FOREST, FOREST, FOREST])
        .hand(P0, &[ORDER])
        .library(P0, &[GRIST])
        .actions(&[
            ME.casts(ORDER),
            Resolve,
            ME.picks_up_to(GRIST),
            ME.controls(GRIST, 1),
            ME.creature(GRIST, false),
            ME.has_loyalty(GRIST, 3),
            ME.has(Zone::Graveyard, BEAR, 1),
        ]),
];

pub const CUB_FETCH_LOOP: &[Scenario] = &[
    Scenario::new("An earthbent Windswept Heath fetches Bayou and returns tapped")
        .interaction(&[HEATH, BAYOU])
        .battlefield(P0, &[FOREST, SWAMP])
        .hand(P0, &[CUB, HEATH])
        .library(P0, &[BAYOU])
        .actions(&[
            ME.plays(HEATH),
            ME.casts(CUB),
            Resolve,
            ME.targets(HEATH),
            Resolve,
            ME.creature(HEATH, true),
            ME.activates(HEATH, 0),
            Resolve,
            ME.controls(HEATH, 1),
            ME.tapped(HEATH, 1),
            ME.creature(HEATH, false),
            Resolve,
            ME.picks_up_to(BAYOU),
            ME.controls(BAYOU, 1),
        ]),
    Scenario::new("Quirion Ranger returns an earthbent Forest to hand and earthbend stays quiet")
        .interaction(&[RANGER])
        .battlefield(P0, &[FOREST, SWAMP, RANGER])
        .hand(P0, &[CUB])
        .actions(&[
            ME.casts(CUB),
            Resolve,
            ME.targets(FOREST),
            Resolve,
            ME.activates(RANGER, 0),
            ME.targets(RANGER),
            Resolve,
            ME.has(Zone::Hand, FOREST, 1),
            ME.controls(FOREST, 0),
            ME.has(Zone::Graveyard, FOREST, 0),
            stack(0),
        ]),
];

pub const CRADLE_BURST: &[Scenario] =
    &[
        Scenario::new("Gaea's Cradle counts an earthbent land and Dryad Arbor")
            .interaction(&[ARBOR, CUB, ZENITH])
            .battlefield(P0, &[FOREST, SWAMP, FOREST, CRADLE, ARBOR])
            .hand(P0, &[CUB, ZENITH])
            .library(P0, &[BEAR])
            .actions(&[
                ME.casts(CUB),
                Resolve,
                ME.targets(FOREST),
                Resolve,
                ME.casts(ZENITH),
                ME.x(2),
                ME.tapped(CRADLE, 1),
                Resolve,
                ME.picks_up_to(BEAR),
                ME.controls(BEAR, 1),
            ]),
    ];

pub const SYMBIOTE_UNTAPS: &[Scenario] =
    &[
        Scenario::new("Wirewood Symbiote returns an Elf to untap a tapped mana Elf")
            .interaction(&[MYSTIC, LLANOWAR])
            .battlefield(P0, &[MYSTIC, LLANOWAR, SYMBIOTE])
            .actions(&[
                ME.activates(MYSTIC, 0),
                ME.tapped(MYSTIC, 1),
                ME.activates(SYMBIOTE, 0),
                ME.targets(MYSTIC),
                ME.picks(LLANOWAR),
                Resolve,
                ME.tapped(MYSTIC, 0),
                ME.has(Zone::Hand, LLANOWAR, 1),
                ME.controls(LLANOWAR, 0),
            ]),
    ];

pub const SHEPHERD_PROTECTS: &[Scenario] = &[
    Scenario::new("Allosaurus Shepherd keeps Natural Order from being countered")
        .interaction(&[ORDER, GRIST])
        .battlefield(P0, &[SHEPHERD, BEAR, FOREST, FOREST, FOREST, FOREST])
        .battlefield(P1, &[names::ISLAND; 2])
        .hand(P0, &[ORDER])
        .hand(P1, &[props::INSTANT.card])
        .library(P0, &[GRIST])
        .actions(&[
            ME.casts(ORDER),
            ME.picks(BEAR),
            THEM.casts(props::INSTANT.card),
            Resolve,
            Resolve,
            ME.picks_up_to(GRIST),
            ME.has(Zone::Graveyard, ORDER, 1),
            ME.controls(GRIST, 1),
        ]),
    Scenario::new("Allosaurus Shepherd makes each Elf a 5/5 Dinosaur until end of turn")
        .interaction(&[MYSTIC])
        .battlefield(
            P0,
            &[
                SHEPHERD, MYSTIC, FOREST, FOREST, FOREST, FOREST, FOREST, FOREST,
            ],
        )
        .actions(&[
            ME.activates(SHEPHERD, 2),
            Resolve,
            ME.pt(MYSTIC, 5, 5),
            ME.pt(SHEPHERD, 5, 5),
            ME.has_subtype(MYSTIC, Subtype::Dinosaur, true),
        ]),
];

pub const VIBRANCE_MODES: &[Scenario] = &[
    Scenario::new("Vibrance evoked for two green mana searches for a land and gains 2 life")
        .battlefield(P0, &[FOREST, FOREST])
        .hand(P0, &[VIBRANCE])
        .library(P0, &[names::PLAINS, props::VANILLA.card])
        .actions(&[
            EVOKE,
            Resolve,
            ME.answers(
                DecisionKind::TriggerOrder,
                Pick::Trigger {
                    card: VIBRANCE,
                    ability: 2,
                },
            ),
            Resolve,
            ME.picks_up_to(names::PLAINS),
            Resolve,
            ME.has(Zone::Graveyard, VIBRANCE, 1),
            ME.life(22),
            ME.has(Zone::Hand, names::PLAINS, 1),
        ]),
    Scenario::new("Vibrance cast with two red mana deals 3 damage and does not search")
        .battlefield(
            P0,
            &[
                names::MOUNTAIN,
                names::MOUNTAIN,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
            ],
        )
        .hand(P0, &[VIBRANCE])
        .library(P0, &[names::PLAINS])
        .actions(&[
            ME.casts(VIBRANCE),
            Resolve,
            ME.targets_player(THEM),
            Resolve,
            THEM.life(17),
            ME.life(20),
            ME.has(Zone::Library, names::PLAINS, 1),
        ]),
];

pub const OUPHE_SHUTS_ARTIFACT_MANA: &[Scenario] =
    &[
        Scenario::new("Collector Ouphe stops Lotus Petal but not Gaea's Cradle or an Elf")
            .interaction(&[MYSTIC, CRADLE, PETAL, ZENITH])
            .battlefield(P0, &[OUPHE, MYSTIC, CRADLE, PETAL])
            .hand(P0, &[ZENITH])
            .library(P0, &[BEAR])
            .actions(&[
                ME.casts(ZENITH),
                ME.x(2),
                ME.tapped(CRADLE, 1),
                ME.tapped(MYSTIC, 1),
                ME.controls(PETAL, 1),
                Resolve,
                ME.picks_up_to(BEAR),
                ME.controls(BEAR, 1),
            ]),
    ];

pub const SABERTOOTH_BOUNCES: &[Scenario] = &[
    Scenario::new("Temur Sabertooth bounces Badgermole Cub to survive Lightning Bolt")
        .interaction(&[BOLT, CUB])
        .battlefield(P0, &[SABERTOOTH, CUB, FOREST, FOREST])
        .battlefield(P1, &[names::MOUNTAIN])
        .hand(P1, &[BOLT])
        .actions(&[
            ME.passes(),
            THEM.casts(BOLT),
            THEM.targets(SABERTOOTH),
            ME.activates(SABERTOOTH, 0),
            Resolve,
            ME.yes(),
            Resolve,
            ME.controls(SABERTOOTH, 1),
            ME.has(Zone::Hand, CUB, 1),
        ]),
    Scenario::new("Temur Sabertooth bounces Craterhoof Behemoth to survive Lightning Bolt")
        .interaction(&[BOLT, HOOF])
        .battlefield(P0, &[SABERTOOTH, HOOF, FOREST, FOREST])
        .battlefield(P1, &[names::MOUNTAIN])
        .hand(P1, &[BOLT])
        .actions(&[
            ME.passes(),
            THEM.casts(BOLT),
            THEM.targets(SABERTOOTH),
            ME.activates(SABERTOOTH, 0),
            Resolve,
            ME.yes(),
            Resolve,
            ME.controls(SABERTOOTH, 1),
            ME.has(Zone::Hand, HOOF, 1),
        ]),
];
