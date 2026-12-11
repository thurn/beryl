//! Crimes ([CR 700.13]) and spells cast or copied ([CR 707.10]).
//!
//! [CR 700.13]: https://yawgatog.com/resources/magic-rules/#R70013
//! [CR 707.10]: https://yawgatog.com/resources/magic-rules/#R70710

use vellum_engine::Zone;
use vellum_engine::state::CounterKind;
use vellum_scenario::{P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM};

use crate::{names, props};

const BOLT: &str = names::LIGHTNING_BOLT;
const FORK: &str = names::FORK;
const HUSTLER: &str = names::BLOOD_HUSTLER;
const APPRENTICE: &str = names::WITHERBLOOM_APPRENTICE;
const SAMBAR: &str = props::VANILLA.card;

/// Targeting the opponent and then a creature the opponent controls are two crimes in one
/// turn, and "This ability triggers only once each turn" lets the first alone trigger Blood
/// Hustler's ability.
pub const CRIMES: &[Scenario] =
    &[
        Scenario::new("Blood Hustler gets one counter for two crimes in a turn")
            .interaction(&[BOLT])
            .battlefield(P0, &[HUSTLER, names::MOUNTAIN, names::MOUNTAIN])
            .hand(P0, &[BOLT, BOLT])
            .battlefield(P1, &[SAMBAR])
            .actions(&[
                ME.casts(BOLT),
                ME.targets_player(THEM),
                Resolve,
                Resolve,
                ME.counters(HUSTLER, CounterKind::PlusOne, 1),
                THEM.life(17),
                ME.casts(BOLT),
                ME.targets(SAMBAR),
                Resolve,
                THEM.has(Zone::Graveyard, SAMBAR, 1),
                ME.counters(HUSTLER, CounterKind::PlusOne, 1),
            ]),
    ];

/// Witherbloom Apprentice triggers on Lightning Bolt cast, on Fork cast and on the copy Fork
/// puts on the stack, which is not cast (see CR 707.10) but is copied.
pub const COPIES: &[Scenario] = &[Scenario::new(
    "Witherbloom Apprentice drains for a spell, a spell that copies it and the copy",
)
.interaction(&[BOLT, FORK])
.battlefield(
    P0,
    &[
        APPRENTICE,
        names::MOUNTAIN,
        names::MOUNTAIN,
        names::MOUNTAIN,
    ],
)
.hand(P0, &[BOLT, FORK])
.actions(&[
    ME.casts(BOLT),
    ME.targets_player(THEM),
    Resolve,
    THEM.life(19),
    ME.life(21),
    ME.casts(FORK),
    Resolve,
    THEM.life(18),
    // Fork resolves, and its controller keeps the copy's target.
    Resolve,
    ME.targets_player(THEM),
    Resolve,
    THEM.life(17),
    ME.life(23),
    Resolve,
    Resolve,
    THEM.life(11),
])];
