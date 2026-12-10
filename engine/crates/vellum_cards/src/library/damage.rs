//! Damage ([CR 120](https://yawgatog.com/resources/magic-rules/#R120)).

use vellum_engine::{DecisionKind, TurnStep, Zone, state::CounterKind};
use vellum_scenario::{Action, Assertion, P0, P1, Permanent, Scenario};

use vellum_scenario_types::{ME, Resolve, THEM, advance_to};

use crate::{names, props};

/// Damage an effect deals to a player is loss of life for that player alone
/// ([CR 120.3a](https://yawgatog.com/resources/magic-rules/#R1203a)): "Damage dealt to a
/// player by a source without infect causes that player to lose that much life." The seed is
/// one whose first flip is lost, so the artifact deals 3 to its controller.
pub const SCENARIOS: &[Scenario] =
    &[
        Scenario::new("Damage an effect deals to a player is that player's life lost")
            .seed(LOST_SEED)
            .at(1, P0, TurnStep::PostcombatMain)
            .permanents(P1, &[Permanent::new(names::MANA_CRYPT)])
            .library(P0, &[names::ISLAND])
            .library(P1, &[names::ISLAND, names::ISLAND])
            .actions(&[
                Action::AdvanceTo {
                    turn: 2,
                    step: TurnStep::Upkeep,
                },
                Action::pass(P1),
                Action::assert(Assertion::Life {
                    player: P1,
                    life: 17,
                }),
                Action::assert(Assertion::Life {
                    player: P0,
                    life: 20,
                }),
            ]),
    ];

const LOST_SEED: u64 = 2;

const BOLT: &str = names::LIGHTNING_BOLT;
const SAMBAR: &str = props::VANILLA.card;
const FLIER: &str = props::FLIER.card;

const fn bolt_with_targets(name: &'static str) -> Scenario {
    Scenario::new(name)
        .hand(P0, &[BOLT])
        .battlefield(P0, &[names::MOUNTAIN, SAMBAR])
        .battlefield(P1, &[names::PLAINS, FLIER])
}

pub const ANY_TARGET: &[Scenario] = &[
    bolt_with_targets("Any target includes both players and both creatures").actions(&[
        ME.casts(BOLT),
        ME.deciding(DecisionKind::Target, 4),
        ME.targets_player(THEM),
        Resolve,
        THEM.life(17),
        ME.life(20),
        ME.has(Zone::Graveyard, BOLT, 1),
        ME.controls(SAMBAR, 1),
        THEM.controls(FLIER, 1),
    ]),
    bolt_with_targets("Lethal damage destroys only the targeted creature").actions(&[
        ME.casts(BOLT),
        ME.targets(FLIER),
        Resolve,
        THEM.has(Zone::Graveyard, FLIER, 1),
        ME.controls(SAMBAR, 1),
        ME.life(20),
        THEM.life(20),
    ]),
    bolt_with_targets("Any target includes the caster").actions(&[
        ME.casts(BOLT),
        ME.targets_player(ME),
        Resolve,
        ME.life(17),
    ]),
    bolt_with_targets("Any target includes a creature the caster controls").actions(&[
        ME.casts(BOLT),
        ME.targets(SAMBAR),
        Resolve,
        ME.has(Zone::Graveyard, SAMBAR, 1),
    ]),
    Scenario::new("A damage spell does not resolve after its target is returned")
        .hand(P0, &[BOLT, props::INSTANT.card])
        .battlefield(P0, &[names::MOUNTAIN, names::ISLAND, names::ISLAND, FLIER])
        .hand(P1, &[props::REMOVAL.card])
        .battlefield(P1, &[names::ISLAND; 3])
        .actions(&[
            ME.casts(BOLT),
            ME.targets(FLIER),
            ME.passes(),
            THEM.casts(props::REMOVAL.card),
            THEM.targets(FLIER),
            Resolve,
            Resolve,
            ME.has(Zone::Graveyard, BOLT, 1),
            ME.has(Zone::Hand, FLIER, 1),
            ME.life(20),
            THEM.life(20),
        ]),
];

/// With only two points to divide, announcing the targets determines their shares.
/// The next decision is priority (see [CR 601.2d]).
///
/// [CR 601.2d]: https://yawgatog.com/resources/magic-rules/#R6012d
pub const DIVIDED: &[Scenario] = &[
    fire("Two damage to one target needs no share decision").actions(&[
        ME.casts(names::FIRE_ICE),
        ME.target_count(1),
        ME.targets_player(THEM),
        ME.deciding(DecisionKind::Priority, 1),
        Resolve,
        THEM.life(18),
    ]),
    fire("Two damage to two targets gives one to each").actions(&[
        ME.casts(names::FIRE_ICE),
        ME.target_count(2),
        ME.targets_player(ME),
        ME.targets_player(THEM),
        ME.deciding(DecisionKind::Priority, 1),
        Resolve,
        ME.life(19),
        THEM.life(19),
    ]),
];

const fn fire(name: &'static str) -> Scenario {
    Scenario::new(name)
        .hand(P0, &[names::FIRE_ICE])
        .battlefield(P0, &[names::MOUNTAIN, names::ISLAND])
        .battlefield(P1, &[FLIER])
}

const MAZE: &str = names::MAZE_OF_ITH;
const ACE: &str = names::FENCING_ACE;
const BEAR: &str = names::GRIZZLY_BEARS;

pub const COMBAT_PREVENTION: &[Scenario] = &[
    Scenario::new("Maze of Ith cannot pay for a spell")
        .battlefield(P0, &[MAZE])
        .hand(P0, &[props::EQUIPMENT.card])
        .actions(&[
            advance_to(1, TurnStep::PrecombatMain),
            ME.deciding(DecisionKind::Priority, 1),
        ]),
    Scenario::new("An untapped attacker and its blocker both survive both damage steps")
        .interaction(&[ACE])
        .battlefield(P0, &[MAZE, ACE])
        .battlefield(P1, &[BEAR])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(ACE),
            advance_to(1, TurnStep::DeclareAttackers),
            ME.activates(MAZE, 0),
            Resolve,
            ME.tapped(ACE, 0),
            ME.attacking(ACE, 1),
            ME.passes(),
            THEM.chooses(DecisionKind::Blocker, BEAR),
            advance_to(1, TurnStep::PostcombatMain),
            ME.controls(ACE, 1),
            THEM.controls(BEAR, 1),
        ]),
    Scenario::new("Untapping an attacker at end of combat leaves its damage dealt")
        .battlefield(P0, &[MAZE, SAMBAR])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(SAMBAR),
            advance_to(1, TurnStep::EndOfCombat),
            ME.activates(MAZE, 0),
            Resolve,
            ME.tapped(SAMBAR, 0),
            THEM.life(18),
        ]),
    Scenario::new("A combat damage shield still allows a spell to damage the attacker")
        .interaction(&[BOLT])
        .battlefield(P0, &[MAZE, SAMBAR, names::MOUNTAIN])
        .hand(P0, &[BOLT])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(SAMBAR),
            advance_to(1, TurnStep::DeclareAttackers),
            ME.activates(MAZE, 0),
            Resolve,
            ME.casts(BOLT),
            ME.targets(SAMBAR),
            Resolve,
            ME.has(Zone::Graveyard, SAMBAR, 1),
        ]),
    Scenario::new("An attacking creature with vigilance still gets the prevention shield")
        .interaction(&[names::SERRA_ANGEL])
        .battlefield(P0, &[MAZE, names::SERRA_ANGEL])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(names::SERRA_ANGEL),
            advance_to(1, TurnStep::DeclareAttackers),
            ME.tapped(names::SERRA_ANGEL, 0),
            ME.activates(MAZE, 0),
            Resolve,
            advance_to(1, TurnStep::EndOfCombat),
            THEM.life(20),
        ]),
];

/// A creature blocked by two creatures is dealt their damage at once (see [CR 510.2]): "all
/// combat damage that's been assigned is dealt simultaneously." So "whenever this creature is
/// dealt damage" triggers once, for the total, and the ability exists apart from its source
/// once it has triggered (see [CR 113.7a]): "Destruction or removal of the source after that
/// time won't affect the ability." Boros Reckoner deals the 4 damage of the two creatures
/// after it died.
///
/// [CR 510.2]: https://yawgatog.com/resources/magic-rules/#R5102
/// [CR 113.7a]: https://yawgatog.com/resources/magic-rules/#R1137a
pub const DEALT_DAMAGE: &[Scenario] =
    &[
        Scenario::new("A creature blocked by two creatures is dealt damage once, for the total")
            .battlefield(P0, &[names::BOROS_RECKONER])
            .battlefield(P1, &[SAMBAR, BEAR])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(names::BOROS_RECKONER),
                THEM.chooses(DecisionKind::Blocker, SAMBAR),
                THEM.chooses(DecisionKind::Blocker, BEAR),
                ME.chooses(DecisionKind::DamageDivision, SAMBAR),
                ME.chooses(DecisionKind::DamageDivision, BEAR),
                ME.targets_player(THEM),
                ME.has(Zone::Graveyard, names::BOROS_RECKONER, 1),
                Resolve,
                THEM.life(16),
            ]),
    ];

const PROTECTOR: &str = names::SWOOPING_PROTECTOR;
const WOLF: &str = props::GREEN_WHITE_CREATURE.card;

/// Shield counters ([CR 122.1c]): "If damage would be dealt to this permanent, prevent that
/// damage and remove a shield counter from it." Swooping Protector enters with one, blocks a
/// 3/3 and survives with none left; blocking the 3/3 again, it is dealt the damage and dies.
///
/// [CR 122.1c]: https://yawgatog.com/resources/magic-rules/#R1221c
pub const SHIELD_COUNTER: &[Scenario] = &[Scenario::new(
    "A shield counter prevents one combat's damage and the next combat's damage kills",
)
.hand(P0, &[PROTECTOR])
.battlefield(
    P0,
    &[names::PLAINS, names::PLAINS, names::PLAINS, names::PLAINS],
)
.battlefield(P1, &[WOLF])
.library(P0, &[names::PLAINS, names::PLAINS])
.library(P1, &[names::FOREST, names::FOREST])
.actions(&[
    ME.casts(PROTECTOR),
    Resolve,
    ME.counters(PROTECTOR, CounterKind::Shield, 1),
    advance_to(2, TurnStep::BeginningOfCombat),
    THEM.passes(),
    THEM.attacks_with(WOLF),
    Action::choose(P0, DecisionKind::Blocker, PROTECTOR),
    advance_to(2, TurnStep::EndOfCombat),
    ME.has(Zone::Battlefield, PROTECTOR, 1),
    ME.counters(PROTECTOR, CounterKind::Shield, 0),
    advance_to(3, TurnStep::BeginningOfCombat),
    ME.passes(),
    ME.done_attacking(),
    advance_to(4, TurnStep::BeginningOfCombat),
    THEM.passes(),
    THEM.attacks_with(WOLF),
    Action::choose(P0, DecisionKind::Blocker, PROTECTOR),
    advance_to(4, TurnStep::EndOfCombat),
    ME.has(Zone::Graveyard, PROTECTOR, 1),
    THEM.has(Zone::Battlefield, WOLF, 1),
    ME.life(20),
])];
