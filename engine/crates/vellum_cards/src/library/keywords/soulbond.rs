//! Soulbond ([CR 702.95a](https://yawgatog.com/resources/magic-rules/#R70295a)): "You may pair
//! this creature with another unpaired creature when either enters. They remain paired for as
//! long as you control both of them."

use vellum_engine::Zone;
use vellum_scenario::{P0, Scenario};
use vellum_scenario_types::{ME, Resolve, stack};

use crate::names;

/// The card these scenarios play: a 4/4 with soulbond and "As long as this creature is paired
/// with another creature, each of those creatures gets +4/+4."
pub const SILVERHEART: &str = names::WOLFIR_SILVERHEART;

/// Wolfir Silverheart enters beside a 2/2 and pairs with it, so both get +4/+4. The 2/2 is
/// exiled, so Silverheart is unpaired and a 4/4 again (see CR 702.95e). A creature that enters
/// next triggers Silverheart's other soulbond ability, and the two pair.
pub const SCENARIOS: &[Scenario] = &[Scenario::new(
    "Wolfir Silverheart pairs as it enters, is unpaired when its partner leaves, and pairs again",
)
.interaction(&[names::SWORDS_TO_PLOWSHARES, names::LLANOWAR_ELVES])
.battlefield(
    P0,
    &[
        names::GRIZZLY_BEARS,
        names::FOREST,
        names::FOREST,
        names::FOREST,
        names::FOREST,
        names::FOREST,
        names::FOREST,
        names::PLAINS,
    ],
)
.hand(
    P0,
    &[
        SILVERHEART,
        names::SWORDS_TO_PLOWSHARES,
        names::LLANOWAR_ELVES,
    ],
)
.actions(&[
    ME.casts(SILVERHEART),
    Resolve,
    stack(1),
    Resolve,
    ME.picks_up_to(names::GRIZZLY_BEARS),
    ME.pt(SILVERHEART, 8, 8),
    ME.pt(names::GRIZZLY_BEARS, 6, 6),
    ME.casts(names::SWORDS_TO_PLOWSHARES),
    ME.targets(names::GRIZZLY_BEARS),
    Resolve,
    ME.has(Zone::Exile, names::GRIZZLY_BEARS, 1),
    ME.pt(SILVERHEART, 4, 4),
    ME.casts(names::LLANOWAR_ELVES),
    Resolve,
    stack(1),
    Resolve,
    ME.picks_up_to(names::LLANOWAR_ELVES),
    ME.pt(SILVERHEART, 8, 8),
    ME.pt(names::LLANOWAR_ELVES, 5, 5),
])];
