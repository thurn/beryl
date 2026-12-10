//! Flying, reach, vigilance, fear, intimidate, skulk and horsemanship on cards complete from the
//! card store, which have no file: their definitions are their printed faces with the keywords
//! their Oracle text lists (`vellum_card_build`'s `complete`). The scenarios play them by name,
//! so the oracles check that such a card is a card like any other.

use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{Action, Assertion, P0, P1, Permanent, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, advance_to};

use crate::names;

/// A 4/4 with flying and vigilance, complete from the store.
pub const FLYER: &str = names::SERRA_ANGEL;

/// A vanilla 2/1, complete from the store.
pub const VANILLA: &str = names::SAVANNAH_LIONS;

/// The flyer attacks over the vanilla creature, which can't block it
/// ([CR 702.9b](https://yawgatog.com/resources/magic-rules/#R7029b)): "A creature with flying
/// can't be blocked except by creatures with flying and/or reach." The flyer stays untapped
/// ([CR 702.20b](https://yawgatog.com/resources/magic-rules/#R70220b)): "Attacking doesn't
/// cause creatures with vigilance to tap." So it blocks the vanilla creature in the next turn
/// and kills it.
pub const SCENARIOS: &[Scenario] =
    &[
        Scenario::new("A flyer and a vanilla creature from the store are cast, attack and block")
            .permanents(
                P0,
                &[
                    Permanent::new(names::PLAINS),
                    Permanent::new(names::PLAINS),
                    Permanent::new(names::PLAINS),
                    Permanent::new(names::PLAINS),
                    Permanent::new(names::PLAINS),
                ],
            )
            .permanents(P1, &[Permanent::new(names::PLAINS)])
            .hand(P0, &[FLYER])
            .hand(P1, &[VANILLA])
            .library(P0, &[names::PLAINS, names::PLAINS])
            .library(P1, &[names::PLAINS, names::PLAINS])
            .actions(&[
                Action::cast(P0, FLYER),
                Action::Resolve,
                Action::AdvanceTo {
                    turn: 2,
                    step: TurnStep::PrecombatMain,
                },
                Action::cast(P1, VANILLA),
                Action::Resolve,
                Action::AdvanceTo {
                    turn: 3,
                    step: TurnStep::BeginningOfCombat,
                },
                Action::pass(P0),
                Action::choose(P0, DecisionKind::Attacker, FLYER),
                Action::AdvanceTo {
                    turn: 3,
                    step: TurnStep::EndOfCombat,
                },
                Action::assert(Assertion::Life {
                    player: P1,
                    life: 16,
                }),
                Action::assert(Assertion::Tapped {
                    player: P0,
                    card: FLYER,
                    count: 0,
                }),
                Action::AdvanceTo {
                    turn: 4,
                    step: TurnStep::BeginningOfCombat,
                },
                Action::pass(P1),
                Action::choose(P1, DecisionKind::Attacker, VANILLA),
                Action::choose(P0, DecisionKind::Blocker, FLYER),
                Action::AdvanceTo {
                    turn: 4,
                    step: TurnStep::EndOfCombat,
                },
                Action::assert(Assertion::Count {
                    player: P1,
                    zone: Zone::Graveyard,
                    card: Some(VANILLA),
                    count: 1,
                }),
                Action::assert(Assertion::Life {
                    player: P0,
                    life: 20,
                }),
            ]),
    ];

/// A black 2/1 with fear, complete from the store.
pub const FEAR: &str = names::DROSS_PROWLER;
/// A black 4/1 with intimidate, complete from the store.
pub const INTIMIDATE: &str = names::HIGHBORN_GHOUL;
/// A blue 2/1 with skulk, complete from the store.
pub const SKULK: &str = names::FURTIVE_HOMUNCULUS;
/// A white 2/2 with horsemanship, complete from the store.
pub const HORSEMANSHIP: &str = names::SHU_CAVALRY;

/// A green 2/2.
const BEARS: &str = names::BALDUVIAN_BEARS;
/// A colorless 0/2 artifact creature with flying.
const ORNITHOPTER: &str = names::ORNITHOPTER;
/// A green 6/4.
const WURM: &str = names::CRAW_WURM;

/// Dross Prowler attacks Balduvian Bears' and Ornithopter's controller. Only Ornithopter, an
/// artifact creature, is offered as a blocker
/// ([CR 702.36b](https://yawgatog.com/resources/magic-rules/#R70236b)): "A creature with fear
/// can't be blocked except by artifact creatures and/or black creatures." The two candidates
/// are Ornithopter and declaring no blockers.
pub const FEAR_SCENARIOS: &[Scenario] =
    &[
        Scenario::new("Fear lets an artifact creature block and not a green one")
            .battlefield(P0, &[FEAR])
            .battlefield(P1, &[BEARS, ORNITHOPTER])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(FEAR),
                THEM.deciding(DecisionKind::Blocker, 2),
                Action::choose(P1, DecisionKind::Blocker, ORNITHOPTER),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.has(Zone::Graveyard, ORNITHOPTER, 1),
                THEM.has(Zone::Battlefield, BEARS, 1),
                ME.has(Zone::Battlefield, FEAR, 1),
                THEM.life(20),
            ]),
    ];

/// Highborn Ghoul, which is black, attacks. Balduvian Bears, which are green, can't block it,
/// and Dross Prowler, which is black, can
/// ([CR 702.13b](https://yawgatog.com/resources/magic-rules/#R70213b)): "A creature with
/// intimidate can't be blocked except by artifact creatures and/or creatures that share a color
/// with it."
pub const INTIMIDATE_SCENARIOS: &[Scenario] =
    &[
        Scenario::new("Intimidate lets a creature that shares a color block and not another")
            .battlefield(P0, &[INTIMIDATE])
            .battlefield(P1, &[BEARS, FEAR])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(INTIMIDATE),
                THEM.deciding(DecisionKind::Blocker, 2),
                Action::choose(P1, DecisionKind::Blocker, FEAR),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.has(Zone::Graveyard, FEAR, 1),
                ME.has(Zone::Graveyard, INTIMIDATE, 1),
                THEM.has(Zone::Battlefield, BEARS, 1),
                THEM.life(20),
            ]),
    ];

/// Furtive Homunculus, of power 2, attacks. Craw Wurm, of power 6, can't block it, and
/// Balduvian Bears, of power 2, can
/// ([CR 702.118b](https://yawgatog.com/resources/magic-rules/#R702118b)): "A creature with
/// skulk can't be blocked by creatures with greater power." Skulk matters only as blockers are
/// declared (see CR 509.1b): Giant Growth on the blocking Bears after that leaves the block in
/// place, and the Bears, a 5/5 now, kill the Homunculus and survive.
pub const SKULK_SCENARIOS: &[Scenario] = &[
    Scenario::new("Skulk lets a creature of equal power block and not one of greater power")
        .battlefield(P0, &[SKULK])
        .battlefield(P1, &[WURM, BEARS])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(SKULK),
            THEM.deciding(DecisionKind::Blocker, 2),
            Action::choose(P1, DecisionKind::Blocker, BEARS),
            advance_to(1, TurnStep::EndOfCombat),
            THEM.has(Zone::Graveyard, BEARS, 1),
            ME.has(Zone::Graveyard, SKULK, 1),
            THEM.has(Zone::Battlefield, WURM, 1),
            THEM.life(20),
        ]),
    Scenario::new("A skulk block stands after the blocker's power grows")
        .interaction(&[names::GIANT_GROWTH])
        .battlefield(P0, &[SKULK, names::FOREST])
        .hand(P0, &[names::GIANT_GROWTH])
        .battlefield(P1, &[BEARS])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(SKULK),
            ME.passes(),
            THEM.chooses(DecisionKind::Blocker, BEARS),
            advance_to(1, TurnStep::DeclareBlockers),
            ME.casts(names::GIANT_GROWTH),
            ME.targets(BEARS),
            Resolve,
            THEM.pt(BEARS, 5, 5),
            advance_to(1, TurnStep::EndOfCombat),
            ME.has(Zone::Graveyard, SKULK, 1),
            THEM.has(Zone::Battlefield, BEARS, 1),
            THEM.life(20),
        ]),
];

/// Shu Cavalry attacks, and Balduvian Bears can't block it, so its damage is dealt to the
/// player. Then Shu Cavalry blocks an attacking Balduvian Bears
/// ([CR 702.31b](https://yawgatog.com/resources/magic-rules/#R70231b)): "A creature with
/// horsemanship can't be blocked by creatures without horsemanship. A creature with
/// horsemanship can block a creature with or without horsemanship." Horsemanship has nothing
/// to do with flying or reach, so neither Serra Angel nor Giant Spider can block it.
pub const HORSEMANSHIP_SCENARIOS: &[Scenario] = &[
    Scenario::new("Horsemanship can't be blocked by a creature without it")
        .battlefield(P0, &[HORSEMANSHIP])
        .battlefield(P1, &[BEARS])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(HORSEMANSHIP),
            advance_to(1, TurnStep::EndOfCombat),
            THEM.life(18),
            THEM.has(Zone::Battlefield, BEARS, 1),
        ]),
    Scenario::new("Horsemanship can't be blocked by flying or reach")
        .battlefield(P0, &[HORSEMANSHIP])
        .battlefield(P1, &[FLYER, names::GIANT_SPIDER])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(HORSEMANSHIP),
            advance_to(1, TurnStep::EndOfCombat),
            THEM.life(18),
        ]),
    Scenario::new("A creature with horsemanship blocks one without it")
        .battlefield(P0, &[BEARS])
        .battlefield(P1, &[HORSEMANSHIP])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(BEARS),
            Action::choose(P1, DecisionKind::Blocker, HORSEMANSHIP),
            advance_to(1, TurnStep::EndOfCombat),
            ME.has(Zone::Graveyard, BEARS, 1),
            THEM.has(Zone::Graveyard, HORSEMANSHIP, 1),
            THEM.life(20),
        ]),
];
