//! Rules-library scenarios for limits on a spell's mana value.

use vellum_engine::card::{Castings, FaceIx};
use vellum_engine::state::CounterKind;
use vellum_engine::{DecisionKind, Zone};
use vellum_scenario::{Action, P0, P1, Pick, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, stack};

use crate::{names, props};

const LAVINIA: &str = names::LAVINIA_AZORIUS_RENEGADE;

pub const CAST_MANA_VALUE_LIMIT: &[Scenario] = &[
    Scenario::new("Extra mana pays for a creature but cannot lift the noncreature casting limit")
        .interaction(&[names::MANA_CRYPT, names::CHROMATIC_LANTERN])
        .hand(P0, &[props::VANILLA.card, names::CHROMATIC_LANTERN])
        .battlefield(P0, &[names::ISLAND, names::MANA_CRYPT])
        .battlefield(P1, &[LAVINIA])
        .actions(&[
            ME.deciding(DecisionKind::Priority, 2), // Pass or cast the creature.
            ME.casts(props::VANILLA.card),
            Resolve,
            ME.controls(props::VANILLA.card, 1),
        ]),
    Scenario::new("Lavinia's controller can cast over the land count and spend no mana")
        .interaction(&[names::MANA_CRYPT, names::CHROMATIC_LANTERN])
        .hand(
            P0,
            &[names::CHROMATIC_LANTERN, props::COLORLESS_CREATURE.card],
        )
        .battlefield(P0, &[LAVINIA, names::ISLAND, names::MANA_CRYPT])
        .actions(&[
            ME.casts(names::CHROMATIC_LANTERN),
            Resolve,
            ME.controls(names::CHROMATIC_LANTERN, 1),
            ME.casts(props::COLORLESS_CREATURE.card),
            Resolve,
            ME.controls(props::COLORLESS_CREATURE.card, 1),
        ]),
    Scenario::new("A free alternative cost cannot lower a spell's mana value")
        .interaction(&[names::SNUFF_OUT])
        .hand(P0, &[names::SNUFF_OUT, names::SWAMP])
        .battlefield(P0, &[names::SWAMP, names::SWAMP, names::SWAMP])
        .battlefield(P1, &[LAVINIA, props::VANILLA.card])
        .actions(&[
            ME.deciding(DecisionKind::Priority, 2), // Pass or play the fourth land.
            ME.plays(names::SWAMP),
            Action::Cast {
                player: P0,
                card: names::SNUFF_OUT,
                face: FaceIx::FRONT,
                costs: Castings::only(0),
            },
            ME.targets(LAVINIA),
            stack(2),
            Resolve,
            ME.life(16),
            THEM.controls(LAVINIA, 1),
        ]),
    Scenario::new("Paying a tax on a free cast stops Lavinia from triggering")
        .interaction(&[names::SNUFF_OUT, names::THALIA_GUARDIAN_OF_THRABEN])
        .hand(P0, &[names::SNUFF_OUT])
        .battlefield(P0, &[names::SWAMP; 4])
        .battlefield(P1, &[LAVINIA, names::THALIA_GUARDIAN_OF_THRABEN])
        .actions(&[
            Action::Cast {
                player: P0,
                card: names::SNUFF_OUT,
                face: FaceIx::FRONT,
                costs: Castings::only(0),
            },
            ME.targets(LAVINIA),
            stack(1),
            Resolve,
            ME.life(16),
            THEM.controls(LAVINIA, 0),
        ]),
    Scenario::new("The casting limit reads a split half separately from the fused spell")
        .interaction(&[names::MANA_CRYPT, names::OMNISCIENCE, names::WEAR_TEAR])
        .hand(P0, &[names::WEAR_TEAR])
        .battlefield(P0, &[names::MOUNTAIN, names::PLAINS, names::MANA_CRYPT])
        .battlefield(P1, &[LAVINIA, props::ARTIFACT.card, names::OMNISCIENCE])
        .actions(&[
            ME.deciding(DecisionKind::Priority, 3), // Pass or cast either half.
            ME.casts_face(names::WEAR_TEAR, FaceIx::BACK),
            Resolve,
            THEM.controls(names::OMNISCIENCE, 0),
        ]),
    Scenario::new("An Adventure uses its own mana value under a casting limit")
        .interaction(&[names::BRAZEN_BORROWER])
        .hand(P0, &[names::BRAZEN_BORROWER])
        .battlefield(P0, &[names::ISLAND, names::ISLAND])
        .battlefield(P1, &[LAVINIA, props::VANILLA.card])
        .actions(&[
            ME.casts_face(names::BRAZEN_BORROWER, FaceIx::BACK),
            ME.targets(props::VANILLA.card),
            Resolve,
            THEM.has(Zone::Hand, props::VANILLA.card, 1),
            ME.has(Zone::Exile, names::BRAZEN_BORROWER, 1),
        ]),
    Scenario::new("A spell can choose X that makes its mana value equal the land count")
        .interaction(&[names::ANCIENT_TOMB, names::WRATH_OF_THE_SKIES])
        .hand(P0, &[names::WRATH_OF_THE_SKIES])
        .battlefield(P0, &[names::PLAINS, names::PLAINS, names::ANCIENT_TOMB])
        .battlefield(P1, &[LAVINIA])
        .actions(&[
            ME.casts(names::WRATH_OF_THE_SKIES),
            ME.deciding(DecisionKind::X, 2), // The Tomb could pay for X = 2.
            ME.x(1),
            Resolve,
            ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
            ME.player_counters(CounterKind::Energy, 1),
            THEM.controls(LAVINIA, 1),
        ]),
];
