//! Fight ([CR 701.14](https://yawgatog.com/resources/magic-rules/#R70114)).

use vellum_engine::Zone;
use vellum_scenario::{P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, stack};

use crate::names;

const PREY: &str = names::PREY_UPON;
const WURM: &str = names::CRAW_WURM;
const BEARS: &str = names::BALDUVIAN_BEARS;
const BOLT: &str = names::LIGHTNING_BOLT;
const DRAKE: &str = names::WIND_DRAKE;

/// Prey Upon has Craw Wurm, a 6/4, fight Balduvian Bears, a 2/2 ([CR 701.14a]): "Each of those
/// creatures deals damage equal to its power to the other creature." The Bears die and the
/// Wurm, dealt 2, survives. When the caster's Bears are destroyed in response, that target is
/// illegal and neither creature deals damage ([CR 701.14b]): "If one or both creatures are illegal targets
/// for a resolving spell or ability that instructs them to fight, neither of them fights or
/// deals damage."
///
/// [CR 701.14a]: https://yawgatog.com/resources/magic-rules/#R70114a
/// [CR 701.14b]: https://yawgatog.com/resources/magic-rules/#R70114b
pub const SCENARIOS: &[Scenario] = &[
    Scenario::new("Craw Wurm fights Balduvian Bears: the Bears die and the Wurm survives")
        .battlefield(P0, &[names::FOREST, WURM])
        .hand(P0, &[PREY])
        .library(P0, &[names::FOREST])
        .battlefield(P1, &[BEARS])
        .library(P1, &[names::MOUNTAIN])
        .actions(&[
            // Each target has one candidate, so neither is asked.
            ME.casts(PREY),
            Resolve,
            ME.controls(WURM, 1),
            THEM.controls(BEARS, 0),
            THEM.has(Zone::Graveyard, BEARS, 1),
        ]),
    Scenario::new("Prey Upon whose creature dies in response deals no damage")
        .interaction(&[BOLT])
        .battlefield(P0, &[names::FOREST, BEARS])
        .hand(P0, &[PREY])
        .library(P0, &[names::FOREST])
        .battlefield(P1, &[names::MOUNTAIN, DRAKE])
        .hand(P1, &[BOLT])
        .library(P1, &[names::MOUNTAIN])
        .actions(&[
            ME.casts(PREY),
            THEM.casts(BOLT),
            THEM.targets(BEARS),
            stack(0),
            ME.has(Zone::Graveyard, BEARS, 1),
            THEM.controls(DRAKE, 1),
        ]),
];
