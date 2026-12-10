//! Defender, fear, intimidate, skulk and horsemanship with test-only creatures: who may attack,
//! who may block whom, and that a block declared under these restrictions stays declared.

use vellum_card::continuous::{LayerSpec, Modification};
use vellum_card::effect::Players;
use vellum_card::phrases::creature_you_control;

use super::cast::Game;
use crate::facade::card::{Ability, CardDef, Colors, Face, Keywords, Objects, Types};
use crate::facade::combat::{attack_decision, attack_refusal, block_decision, can_block};
use crate::facade::continuous::layers;
use crate::facade::decision::Refusal;
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Sink;
use crate::facade::state::{TurnStep, Zone};
use crate::facade::zone::Place;
use crate::facade::{CardTable, Decklist, Layout, Observation, Opt, Profile, Seat, State};

/// A creature card of the test pool, with its colors, types, keywords and abilities.
macro_rules! creature {
    ($name:expr, $power:expr, $toughness:expr, $colors:expr, $types:expr, $keywords:expr,
     $abilities:expr $(,)?) => {
        vellum_card::definition::card(
            $name,
            &[Face {
                types: $types,
                colors: $colors,
                power: Some($power),
                toughness: Some($toughness),
                keywords: $keywords,
                abilities: $abilities,
                has_mana_cost: true,
                ..Face::EMPTY
            }],
        )
    };
}

const CREATURE: Types = Types::CREATURE;
const ARTIFACT_CREATURE: Types = Types::CREATURE.union(Types::ARTIFACT);

static FEAR: CardDef = creature!(
    "Test Fear",
    2,
    1,
    Colors::BLACK,
    CREATURE,
    Keywords::FEAR,
    &[]
);
static FEAR_MENACE: CardDef = creature!(
    "Test Fear Menace",
    3,
    3,
    Colors::BLACK,
    CREATURE,
    Keywords::FEAR.union(Keywords::MENACE),
    &[],
);
static INTIMIDATE_WB: CardDef = creature!(
    "Test White-Black Intimidate",
    2,
    2,
    Colors::WHITE.union(Colors::BLACK),
    CREATURE,
    Keywords::INTIMIDATE,
    &[],
);
static INTIMIDATE_COLORLESS: CardDef = creature!(
    "Test Colorless Intimidate",
    2,
    2,
    Colors::NONE,
    ARTIFACT_CREATURE,
    Keywords::INTIMIDATE,
    &[],
);
static SKULK: CardDef = creature!(
    "Test Skulk",
    2,
    2,
    Colors::BLUE,
    CREATURE,
    Keywords::SKULK,
    &[]
);
static HORSE: CardDef = creature!(
    "Test Horse",
    2,
    2,
    Colors::WHITE,
    CREATURE,
    Keywords::HORSEMANSHIP,
    &[],
);
static FLYING_HORSE: CardDef = creature!(
    "Test Flying Horse",
    2,
    2,
    Colors::WHITE,
    CREATURE,
    Keywords::HORSEMANSHIP.union(Keywords::FLYING),
    &[],
);
static REACHING_HORSE: CardDef = creature!(
    "Test Reaching Horse",
    1,
    1,
    Colors::GREEN,
    CREATURE,
    Keywords::HORSEMANSHIP.union(Keywords::REACH),
    &[],
);
static BIRD: CardDef = creature!(
    "Test Bird",
    1,
    1,
    Colors::BLUE,
    CREATURE,
    Keywords::FLYING,
    &[]
);
static WALL: CardDef = creature!(
    "Test Wall",
    0,
    4,
    Colors::WHITE,
    CREATURE,
    Keywords::DEFENDER,
    &[],
);
static HASTY_WALL: CardDef = creature!(
    "Test Hasty Wall",
    1,
    4,
    Colors::RED,
    CREATURE,
    Keywords::DEFENDER.union(Keywords::HASTE),
    &[],
);
static BEAR: CardDef = creature!(
    "Test Bear",
    2,
    2,
    Colors::GREEN,
    CREATURE,
    Keywords::NONE,
    &[]
);
static BIG_BEAR: CardDef = creature!(
    "Test Big Bear",
    3,
    3,
    Colors::GREEN,
    CREATURE,
    Keywords::NONE,
    &[]
);
static GOBLIN: CardDef = creature!(
    "Test Goblin",
    1,
    1,
    Colors::RED,
    CREATURE,
    Keywords::NONE,
    &[]
);
static ZOMBIE: CardDef = creature!(
    "Test Zombie",
    2,
    2,
    Colors::BLACK,
    CREATURE,
    Keywords::NONE,
    &[]
);
static GREEN_GOLEM: CardDef = creature!(
    "Test Green Golem",
    1,
    1,
    Colors::GREEN,
    ARTIFACT_CREATURE,
    Keywords::NONE,
    &[],
);
static GOLEM: CardDef = creature!(
    "Test Golem",
    1,
    1,
    Colors::NONE,
    ARTIFACT_CREATURE,
    Keywords::NONE,
    &[],
);
/// "Creatures you control have intimidate", as Vela the Night-Clad gives other creatures.
static VELA: CardDef = creature!(
    "Test Vela",
    0,
    4,
    Colors::BLUE.union(Colors::BLACK),
    CREATURE,
    Keywords::NONE,
    &[Ability::static_ability(&LayerSpec {
        affected: Objects::All {
            zone: Zone::Battlefield,
            filter: creature_you_control(),
        },
        condition: None,
        modifications: &[Modification::AddKeywords(Keywords::INTIMIDATE)],
    })],
);
/// "Creatures you control get +2/+0."
static ANTHEM: CardDef = creature!(
    "Test Anthem",
    0,
    1,
    Colors::RED,
    CREATURE,
    Keywords::NONE,
    &[Ability::static_ability(&LayerSpec {
        affected: Objects::All {
            zone: Zone::Battlefield,
            filter: creature_you_control(),
        },
        condition: None,
        modifications: &[Modification::ModifyPt(2, 0)],
    })],
);
/// "Creatures your opponents control get -3/-0."
static WEAKNESS: CardDef = creature!(
    "Test Weakness",
    0,
    4,
    Colors::BLACK,
    CREATURE,
    Keywords::NONE,
    &[Ability::static_ability(&LayerSpec {
        affected: Objects::All {
            zone: Zone::Battlefield,
            filter: Filter::All(&[
                Filter::Types(Types::CREATURE),
                Filter::Whose(&Players::EachOpponent),
            ]),
        },
        condition: None,
        modifications: &[Modification::ModifyPt(-3, 0)],
    })],
);
/// "Creatures your opponents control have defender", as an Aura's "Enchanted creature has
/// defender" gives one creature.
static WARD_OF_WALLS: CardDef = creature!(
    "Test Ward of Walls",
    0,
    4,
    Colors::WHITE,
    CREATURE,
    Keywords::NONE,
    &[Ability::static_ability(&LayerSpec {
        affected: Objects::All {
            zone: Zone::Battlefield,
            filter: Filter::All(&[
                Filter::Types(Types::CREATURE),
                Filter::Whose(&Players::EachOpponent),
            ]),
        },
        condition: None,
        modifications: &[Modification::AddKeywords(Keywords::DEFENDER)],
    })],
);

static CARDS: CardTable = CardTable::new(&[
    &super::LAND,
    &FEAR,
    &FEAR_MENACE,
    &INTIMIDATE_WB,
    &INTIMIDATE_COLORLESS,
    &SKULK,
    &HORSE,
    &FLYING_HORSE,
    &REACHING_HORSE,
    &BIRD,
    &WALL,
    &HASTY_WALL,
    &BEAR,
    &BIG_BEAR,
    &GOBLIN,
    &ZOMBIE,
    &GREEN_GOLEM,
    &GOLEM,
    &VELA,
    &WARD_OF_WALLS,
    &ANTHEM,
    &WEAKNESS,
]);

const DECK: &Decklist = &[
    (18, super::LAND.name),
    (2, FEAR.name),
    (2, FEAR_MENACE.name),
    (2, INTIMIDATE_WB.name),
    (2, INTIMIDATE_COLORLESS.name),
    (2, SKULK.name),
    (2, HORSE.name),
    (2, FLYING_HORSE.name),
    (2, REACHING_HORSE.name),
    (2, BIRD.name),
    (2, WALL.name),
    (2, HASTY_WALL.name),
    (3, BEAR.name),
    (2, BIG_BEAR.name),
    (2, GOBLIN.name),
    (2, ZOMBIE.name),
    (2, GREEN_GOLEM.name),
    (2, GOLEM.name),
    (2, VELA.name),
    (2, WARD_OF_WALLS.name),
    (2, ANTHEM.name),
    (1, WEAKNESS.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Puts `name` onto `player`'s battlefield, ready to attack or block.
fn put(g: &mut Game, player: Seat, name: &str) -> Slot {
    g.give(player, name, Zone::Battlefield)
}

fn refresh(g: &mut Game) {
    layers::refresh(&mut g.s, &g.t, &mut Sink::off()).unwrap();
}

/// `attacker`, which the active player controls, attacks the other player, in the declare
/// blockers step, with the layer results current.
fn attacks(g: &mut Game, attacker: Slot) {
    g.at(g.me, TurnStep::DeclareBlockers);
    let permanent = g.s.permanent_at(attacker).unwrap();
    g.s.declare_attacker(permanent, g.them);
    refresh(g);
}

/// The attacker `name` of the active player attacks, and each creature of `blockers` is a
/// creature of the other player's: whether each may block it, in the order given.
fn blockable_by(attacker: &str, blockers: &[&str]) -> Vec<bool> {
    let mut g = game();
    let me = g.me;
    let slot = put(&mut g, me, attacker);
    let them = g.them;
    let blockers: Vec<Slot> = blockers
        .iter()
        .map(|name| put(&mut g, them, name))
        .collect();
    attacks(&mut g, slot);
    blockers
        .iter()
        .map(|&b| can_block(&g.s, &g.t, b, slot))
        .collect()
}

/// The blockers the defending player is offered first, `Done` aside.
fn offered_blockers<L: Layout>(s: &State<L>, g: &Game) -> Vec<Opt<L>> {
    let d = block_decision(s, &g.t, None).unwrap();
    (0..u16::try_from(d.len()).unwrap())
        .filter_map(|c| d.candidates.option(crate::facade::Choice(c)))
        .filter(|opt| !matches!(opt, Opt::Done))
        .collect()
}

/// The name of the creature an `Opt::Block` offers.
fn block_name<L: Layout>(s: &State<L>, g: &Game, opt: &Opt<L>) -> String {
    let Opt::Block(slot) = *opt else {
        panic!("not a block: {opt:?}");
    };
    s.definition_name(&g.t, slot).to_owned()
}

/// The creatures offered to attack, `Done` aside.
fn offered_attackers(g: &Game) -> Vec<Opt> {
    let d = attack_decision(&g.s, &g.t, None).unwrap();
    (0..u16::try_from(d.len()).unwrap())
        .filter_map(|c| d.candidates.option(crate::facade::Choice(c)))
        .filter(|opt| !matches!(opt, Opt::Done))
        .collect()
}

#[test]
fn fear_is_blocked_only_by_artifact_or_black_creatures() {
    assert_eq!(
        blockable_by(
            FEAR.name,
            &[GREEN_GOLEM.name, ZOMBIE.name, BEAR.name, GOBLIN.name]
        ),
        [true, true, false, false]
    );
}

#[test]
fn intimidate_is_blocked_by_artifact_creatures_and_creatures_sharing_a_color() {
    assert_eq!(
        blockable_by(
            INTIMIDATE_WB.name,
            &[
                GREEN_GOLEM.name,
                ZOMBIE.name,
                WALL.name,
                BEAR.name,
                GOBLIN.name
            ]
        ),
        [true, true, true, false, false],
        "an artifact creature of any color, or one sharing either of white and black"
    );
    assert_eq!(
        blockable_by(
            INTIMIDATE_COLORLESS.name,
            &[GOLEM.name, GREEN_GOLEM.name, BEAR.name]
        ),
        [true, true, false],
        "a colorless attacker shares a color with no creature"
    );
}

#[test]
fn skulk_is_blocked_by_equal_power_and_not_greater_power() {
    assert_eq!(
        blockable_by(SKULK.name, &[GOBLIN.name, BEAR.name, BIG_BEAR.name]),
        [true, true, false]
    );
}

/// Skulk is checked as blockers are declared (see CR 509.1b): the attacker growing after the
/// declaration, so that the blocker's power no longer exceeds it or the other way round, does
/// not undo the block.
#[test]
fn a_skulk_block_stays_when_power_changes_after_blocks() {
    let mut g = game();
    let me = g.me;
    let skulk = put(&mut g, me, SKULK.name);
    let them = g.them;
    let bear = put(&mut g, them, BEAR.name);
    attacks(&mut g, skulk);
    assert!(can_block(&g.s, &g.t, bear, skulk));
    let (blocker, attacker) = (
        g.s.permanent_at(bear).unwrap(),
        g.s.permanent_at(skulk).unwrap(),
    );
    g.s.declare_blocker(blocker);
    g.s.block(blocker, attacker).unwrap();
    put(&mut g, them, ANTHEM.name);
    refresh(&mut g);
    assert!(!can_block(&g.s, &g.t, bear, skulk), "a 4/2 now");
    assert!(g.s.object(bear).blocks(skulk), "the block stands");
    assert!(g.s.object(skulk).is_blocked());
}

/// Skulk compares the actual power, even below zero (a Scryfall ruling on Furtive Homunculus):
/// a skulk attacker of power -1 can't be blocked by a creature of power 0.
#[test]
fn skulk_compares_power_below_zero() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let skulk = put(&mut g, me, SKULK.name);
    put(&mut g, them, WEAKNESS.name);
    let ward = put(&mut g, them, WARD_OF_WALLS.name);
    attacks(&mut g, skulk);
    assert_eq!(g.s.power(&g.t, skulk), -1);
    assert_eq!(g.s.power(&g.t, ward), 0);
    assert!(!can_block(&g.s, &g.t, ward, skulk));
}

#[test]
fn horsemanship_with_flying_needs_a_blocker_with_horsemanship_and_flying_or_reach() {
    assert_eq!(
        blockable_by(
            FLYING_HORSE.name,
            &[
                HORSE.name,
                BIRD.name,
                FLYING_HORSE.name,
                REACHING_HORSE.name,
                BEAR.name
            ]
        ),
        [false, false, true, true, false]
    );
    assert_eq!(
        blockable_by(HORSE.name, &[HORSE.name, BIRD.name, BEAR.name]),
        [true, false, false]
    );
    assert_eq!(
        blockable_by(BEAR.name, &[HORSE.name]),
        [true],
        "horsemanship blocks a creature without it"
    );
}

/// With menace too, two eligible blockers are needed: a creature fear excludes does not make
/// up the pair, so one artifact creature beside a green one offers no block.
#[test]
fn fear_with_menace_needs_two_eligible_blockers() {
    let mut g = game();
    let me = g.me;
    let attacker = put(&mut g, me, FEAR_MENACE.name);
    let them = g.them;
    let golem = put(&mut g, them, GOLEM.name);
    put(&mut g, them, BEAR.name);
    attacks(&mut g, attacker);
    assert_eq!(offered_blockers(&g.s, &g), []);

    let zombie = put(&mut g, them, ZOMBIE.name);
    refresh(&mut g);
    let mut offered = offered_blockers(&g.s, &g);
    offered.sort_by_key(|opt| format!("{opt:?}"));
    let mut expected = vec![Opt::Block(golem), Opt::Block(zombie)];
    expected.sort_by_key(|opt| format!("{opt:?}"));
    assert_eq!(offered, expected, "the artifact and the black creature");
}

#[test]
fn defender_cant_attack_even_with_haste() {
    let mut g = game();
    let me = g.me;
    let wall = put(&mut g, me, WALL.name);
    let hasty = put(&mut g, me, HASTY_WALL.name);
    g.s.board().set_sick(hasty, true);
    let bear = put(&mut g, me, BEAR.name);
    g.at(me, TurnStep::DeclareAttackers);
    refresh(&mut g);
    assert_eq!(offered_attackers(&g), [Opt::attack(bear)]);
    for slot in [wall, hasty] {
        assert_eq!(
            attack_refusal(Observation::new(&g.s, me), &g.t, slot),
            Some(Refusal::CantAttack)
        );
    }
}

#[test]
fn granted_defender_stops_an_attack_until_its_source_leaves() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let bear = put(&mut g, me, BEAR.name);
    let ward = put(&mut g, them, WARD_OF_WALLS.name);
    g.at(me, TurnStep::DeclareAttackers);
    refresh(&mut g);
    assert_eq!(offered_attackers(&g), []);
    assert_eq!(
        attack_refusal(Observation::new(&g.s, me), &g.t, bear),
        Some(Refusal::CantAttack)
    );

    g.s.move_object(&mut Sink::off(), ward, Zone::Graveyard, Place::Top)
        .unwrap();
    refresh(&mut g);
    assert_eq!(offered_attackers(&g), [Opt::attack(bear)]);
}

/// "Creatures you control have intimidate": the green Bear can't be blocked by a red Goblin
/// while the source is on the battlefield, and can once it leaves.
#[test]
fn granted_intimidate_applies_to_other_creatures_and_ends_with_its_source() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let vela = put(&mut g, me, VELA.name);
    let bear = put(&mut g, me, BEAR.name);
    let goblin = put(&mut g, them, GOBLIN.name);
    let golem = put(&mut g, them, GOLEM.name);
    attacks(&mut g, bear);
    assert!(!can_block(&g.s, &g.t, goblin, bear));
    assert!(can_block(&g.s, &g.t, golem, bear));

    g.s.move_object(&mut Sink::off(), vela, Zone::Graveyard, Place::Top)
        .unwrap();
    refresh(&mut g);
    assert!(can_block(&g.s, &g.t, goblin, bear));
}

/// The same position widened to `Large`, where a game goes on once a `Small` list is full,
/// offers the same blockers.
#[test]
fn large_offers_the_same_blocks() {
    let mut g = game();
    let me = g.me;
    let attacker = put(&mut g, me, FEAR.name);
    let them = g.them;
    for name in [GOLEM.name, ZOMBIE.name, BEAR.name, GOBLIN.name] {
        put(&mut g, them, name);
    }
    attacks(&mut g, attacker);
    let small = offered_blockers(&g.s, &g);
    let mut large = g.s.widen();
    layers::refresh(&mut large, &g.t, &mut Sink::off()).unwrap();
    let wide = offered_blockers(&large, &g);
    assert_eq!(small.len(), 2, "the Golem and the Zombie");
    let small: Vec<String> = small.iter().map(|opt| block_name(&g.s, &g, opt)).collect();
    let wide: Vec<String> = wide.iter().map(|opt| block_name(&large, &g, opt)).collect();
    assert_eq!(small, wide);
}
