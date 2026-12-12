//! Blight as an additional cost ([CR 701.68a](https://yawgatog.com/resources/magic-rules/#R70168a)):
//! "To “blight N” means to put N -1/-1 counters on a creature you control." Bogslither's
//! Embrace's "blight 1 or pay {3}" blights where its caster controls a creature and has no
//! {3} to spare, and pays the {3} where they control none (CR 701.68b).

use vellum_engine::Zone;
use vellum_engine::state::CounterKind;
use vellum_scenario::{P0, P1, Permanent, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM};

use crate::{names, props};

const EMBRACE: &str = names::BOGSLITHERS_EMBRACE;

pub const SCENARIOS: &[Scenario] = &[
    Scenario::new("Bogslither's Embrace blights a 2/2, which survives as a 1/1")
        .battlefield(
            P0,
            &[props::GREEN_CREATURE.card, names::SWAMP, names::SWAMP],
        )
        .hand(P0, &[EMBRACE])
        .battlefield(P1, &[props::FLIER.card])
        .actions(&[
            ME.casts(EMBRACE),
            ME.targets(props::FLIER.card),
            ME.counters(props::GREEN_CREATURE.card, CounterKind::MinusOne, 1),
            ME.pt(props::GREEN_CREATURE.card, 1, 1),
            Resolve,
            THEM.has(Zone::Exile, props::FLIER.card, 1),
            ME.has(Zone::Battlefield, props::GREEN_CREATURE.card, 1),
        ]),
    Scenario::new("Bogslither's Embrace costs {3} more without a creature to blight")
        .battlefield(P0, &[names::SWAMP; 5])
        .hand(P0, &[EMBRACE])
        .battlefield(P1, &[props::FLIER.card])
        .actions(&[
            ME.casts(EMBRACE),
            ME.tapped(names::SWAMP, 5),
            Resolve,
            THEM.has(Zone::Exile, props::FLIER.card, 1),
        ]),
    Scenario::new("Bogslither's Embrace may blight a creature the counter kills")
        .battlefield(P0, &[props::VANILLA.card, names::SWAMP, names::SWAMP])
        .hand(P0, &[EMBRACE])
        .battlefield(P1, &[props::FLIER.card])
        .actions(&[
            ME.casts(EMBRACE),
            ME.targets(props::FLIER.card),
            ME.has(Zone::Graveyard, props::VANILLA.card, 1),
            Resolve,
            THEM.has(Zone::Exile, props::FLIER.card, 1),
        ]),
    Scenario::new("Bogslither's Embrace's -1/-1 counter cancels a +1/+1 counter")
        .battlefield(P0, &[names::SWAMP, names::SWAMP])
        .permanents(
            P0,
            &[Permanent::new(props::VANILLA.card).counters(CounterKind::PlusOne, 1)],
        )
        .hand(P0, &[EMBRACE])
        .battlefield(P1, &[props::FLIER.card])
        .actions(&[
            ME.casts(EMBRACE),
            ME.targets(props::FLIER.card),
            ME.counters(props::VANILLA.card, CounterKind::PlusOne, 0),
            ME.counters(props::VANILLA.card, CounterKind::MinusOne, 0),
            ME.pt(props::VANILLA.card, 2, 1),
        ]),
];
