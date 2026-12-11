//! Changing the target of a spell (CR 115.7a): Misdirection, cast for its alternative cost,
//! sends the opponent's Lightning Bolt at another legal target, and leaves a spell with no
//! other legal target as it is.

use vellum_engine::card::{Castings, FaceIx};
use vellum_scenario::prelude::{Action, ME, P0, P1, Resolve, Scenario, THEM, TurnStep, Zone};

use crate::{names, props};

pub const MISDIRECTION: &str = names::MISDIRECTION;

const BOLT: &str = names::LIGHTNING_BOLT;
const SAMBAR: &str = props::VANILLA.card;
const BEARS: &str = props::GREEN_CREATURE.card;
const OUST: &str = props::SORCERY.card;

/// P0 casts Misdirection by exiling the blue instant from their hand.
const PITCHED: Action = Action::Cast {
    player: P0,
    card: MISDIRECTION,
    face: FaceIx::FRONT,
    costs: Castings::only(0),
};

pub const SCENARIOS: &[Scenario] = &[
    Scenario::new("Misdirection sends Lightning Bolt at the opponent's creature")
        .interaction(&[BOLT])
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[SAMBAR])
        .hand(P0, &[MISDIRECTION, props::INSTANT.card])
        .battlefield(P1, &[names::MOUNTAIN, BEARS])
        .hand(P1, &[BOLT])
        .actions(&[
            THEM.casts(BOLT),
            THEM.targets(SAMBAR),
            PITCHED,
            ME.has(Zone::Exile, props::INSTANT.card, 1),
            ME.targets(BEARS),
            Resolve,
            THEM.has(Zone::Graveyard, BEARS, 1),
            ME.controls(SAMBAR, 1),
            ME.has(Zone::Graveyard, MISDIRECTION, 1),
        ]),
    Scenario::new("Misdirection leaves a spell with no other legal target as it is")
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[SAMBAR])
        .hand(P0, &[MISDIRECTION, props::INSTANT.card])
        .battlefield(P1, &[names::PLAINS])
        .hand(P1, &[OUST])
        .actions(&[
            THEM.casts(OUST),
            PITCHED,
            ME.has(Zone::Library, SAMBAR, 1),
            ME.has(Zone::Graveyard, MISDIRECTION, 1),
        ]),
];
