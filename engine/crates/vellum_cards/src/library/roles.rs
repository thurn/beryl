//! Role tokens ([CR 303.7](https://yawgatog.com/resources/magic-rules/#R3037)).

use vellum_engine::Zone;
use vellum_scenario::{P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM};

use crate::{names, props};

const RAGE: &str = names::MONSTROUS_RAGE;
const MONSTER: &str = "Monster";
const VANILLA: &str = props::VANILLA.card;

/// A Role is created attached to the creature without targeting it, and a later Role of the same
/// player on that creature puts the earlier one into the graveyard, while another player's Role
/// stays ([CR 303.7a](https://yawgatog.com/resources/magic-rules/#R3037a)): "If a permanent has
/// more than one Role controlled by the same player attached to it, each of those Roles except
/// the one with the most recent timestamp is put into its owner's graveyard."
pub const SCENARIOS: &[Scenario] = &[
    Scenario::new("A second Role of the same player puts the first into the graveyard")
        .hand(P0, &[RAGE, RAGE])
        .battlefield(P0, &[VANILLA, names::MOUNTAIN, names::MOUNTAIN])
        .actions(&[
            ME.casts(RAGE),
            Resolve,
            // 2/1, +2/+0 until end of turn and +1/+1 from the Monster Role.
            ME.pt(VANILLA, 5, 2),
            ME.controls(MONSTER, 1),
            ME.casts(RAGE),
            Resolve,
            ME.pt(VANILLA, 7, 2),
            ME.controls(MONSTER, 1),
            ME.has_cards(Zone::Graveyard, 2),
        ]),
    // Player 1 answers player 0's Rage with their own, and both resolve.
    Scenario::new("Roles of two players on one creature both stay")
        .hand(P0, &[RAGE])
        .battlefield(P0, &[VANILLA, names::MOUNTAIN])
        .hand(P1, &[RAGE])
        .battlefield(P1, &[names::MOUNTAIN])
        .actions(&[
            ME.casts(RAGE),
            THEM.casts(RAGE),
            Resolve,
            ME.pt(VANILLA, 8, 3),
            ME.controls(MONSTER, 1),
            THEM.controls(MONSTER, 1),
        ]),
];

/// Two Roles a player creates on one creature at once, as Parallel Lives makes them: the player
/// keeps one, as Monstrous Rage's rulings say, and the other goes to the graveyard. The two are
/// identical, so the engine asks nothing.
pub const DOUBLED: &[Scenario] =
    &[
        Scenario::new("Of two Roles created at once on a creature, the player keeps one")
            .hand(P0, &[RAGE])
            .battlefield(P0, &[VANILLA, names::PARALLEL_LIVES, names::MOUNTAIN])
            .interaction(&[names::PARALLEL_LIVES])
            .actions(&[
                ME.casts(RAGE),
                Resolve,
                ME.pt(VANILLA, 5, 2),
                ME.controls(MONSTER, 1),
            ]),
    ];
