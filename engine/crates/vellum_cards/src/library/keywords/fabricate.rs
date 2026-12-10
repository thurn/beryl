//! Fabricate ([CR 702.123](https://yawgatog.com/resources/magic-rules/#R702123)).

use vellum_engine::Zone;
use vellum_engine::state::CounterKind;
use vellum_scenario::{P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, stack};

use crate::names;
use crate::tokens::SERVO_TOKEN;

/// The card these scenarios play: fabricate 1, and "Whenever another creature or artifact you
/// control dies, each opponent loses 1 life."
pub const APPRENTICE: &str = names::MARIONETTE_APPRENTICE;

/// Fabricate's controller chooses as the trigger resolves
/// ([CR 702.123a](https://yawgatog.com/resources/magic-rules/#R702123a)): "When this permanent
/// enters, you may put N +1/+1 counters on it. If you don't, create N 1/1 colorless Servo
/// artifact creature tokens."
pub const SCENARIOS: &[Scenario] = &[
    Scenario::new("Fabricate declined creates a Servo, and the Servo dying drains each opponent")
        .interaction(&[names::LIGHTNING_BOLT])
        .hand(P0, &[APPRENTICE, names::LIGHTNING_BOLT])
        .battlefield(P0, &[names::SWAMP, names::SWAMP, names::MOUNTAIN])
        .actions(&[
            ME.casts(APPRENTICE),
            Resolve,
            Resolve,
            ME.no(),
            ME.controls(SERVO_TOKEN, 1),
            ME.counters(APPRENTICE, CounterKind::PlusOne, 0),
            ME.casts(names::LIGHTNING_BOLT),
            ME.targets(SERVO_TOKEN),
            Resolve,
            Resolve,
            ME.controls(SERVO_TOKEN, 0),
            THEM.life(19),
            ME.life(20),
        ]),
    Scenario::new("Fabricate accepted puts the counter on the creature and creates no Servo")
        .hand(P0, &[APPRENTICE])
        .battlefield(P0, &[names::SWAMP, names::SWAMP])
        .actions(&[
            ME.casts(APPRENTICE),
            Resolve,
            Resolve,
            ME.yes(),
            ME.counters(APPRENTICE, CounterKind::PlusOne, 1),
            ME.pt(APPRENTICE, 2, 3),
            ME.controls(SERVO_TOKEN, 0),
        ]),
    Scenario::new(
        "A Servo put into a library from the battlefield does not die, so nobody loses life",
    )
    .hand(P0, &[APPRENTICE, crate::props::SORCERY.card])
    .battlefield(P0, &[names::SWAMP, names::SWAMP, names::PLAINS])
    .actions(&[
        ME.casts(APPRENTICE),
        Resolve,
        Resolve,
        ME.no(),
        ME.casts(crate::props::SORCERY.card),
        ME.targets(SERVO_TOKEN),
        Resolve,
        ME.controls(SERVO_TOKEN, 0),
        THEM.life(20),
        ME.life(23),
    ]),
    Scenario::new("Fabricate whose creature left creates the Servo without asking")
        .hand(P0, &[APPRENTICE])
        .battlefield(P0, &[names::SWAMP, names::SWAMP])
        .hand(P1, &[crate::props::REMOVAL.card])
        .battlefield(P1, &[names::ISLAND, names::ISLAND, names::ISLAND])
        .actions(&[
            ME.casts(APPRENTICE),
            Resolve,
            stack(1),
            ME.pt(APPRENTICE, 1, 2),
            ME.passes(),
            THEM.casts(crate::props::REMOVAL.card),
            Resolve,
            ME.has(Zone::Hand, APPRENTICE, 1),
            ME.controls(SERVO_TOKEN, 1),
            stack(0),
        ]),
];
