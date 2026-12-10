//! Fight (CR 701.14): two creatures each deal damage equal to their power to the other, at once
//! and not as combat damage. Neither fights when one is gone, is no longer a creature or is an
//! illegal target, and a creature that fights itself is dealt twice its power.

use vellum_card::effect::build::{fight, gain_life, may, nth_target, target, this, you};
use vellum_card::{
    Ability, CardDef, Cost, Face, Keywords, LayerSpec, Modification, ObjectAbility, Protection,
    SourceClass, TargetKind, TargetSpec, Trigger, Types,
};
use vellum_kernel::ids::LargeSlot;
use vellum_kernel::{Number as _, UnsignedNumber as _};

use super::LAND;
use super::cast::{Game, cast, object_index};
use crate::facade::card::Purpose;
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Sink;
use crate::facade::state::Zone;
use crate::facade::zone::Place;
use crate::facade::{CardTable, DecisionKind, Large, Opt, Profile, Replay, Scratch, Step, next};

const CREATURE: Filter = Filter::Types(Types::CREATURE);
const UNTAPPED_CREATURE: Filter = Filter::All(&[CREATURE, Filter::Not(&Filter::Tapped)]);
const ANY_CREATURE: &[TargetSpec] = &[TargetSpec::one(TargetKind::Permanent, CREATURE)];

/// A creature's face with its keywords and abilities.
const fn body(power: i8, toughness: i8, keywords: Keywords, abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::CREATURE,
        power: Some(power),
        toughness: Some(toughness),
        keywords,
        abilities,
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

/// A free sorcery's face with one ability.
const fn sorcery(abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::SORCERY,
        abilities,
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

/// A single-faced card.
const fn card(name: &'static str, faces: &'static [Face]) -> CardDef {
    CardDef {
        name,
        shape: vellum_card::definition::Shape::Single,
        faces,
        tokens: &[],
    }
}

static BEAR: CardDef = card("Test Bear", &[body(2, 2, Keywords::NONE, &[])]);
static WALL: CardDef = card("Test Wall", &[body(2, 5, Keywords::NONE, &[])]);
static GIANT: CardDef = card("Test Giant", &[body(5, 5, Keywords::NONE, &[])]);
static ZERO: CardDef = card("Test Zero", &[body(0, 3, Keywords::NONE, &[])]);
static WEAK: CardDef = card("Test Weak", &[body(-1, 3, Keywords::NONE, &[])]);
static ADDER: CardDef = card("Test Adder", &[body(1, 1, Keywords::DEATHTOUCH, &[])]);
static LINK: CardDef = card("Test Link", &[body(2, 2, Keywords::LIFELINK, &[])]);
static IDOL: CardDef = card("Test Idol", &[body(2, 2, Keywords::INDESTRUCTIBLE, &[])]);

static FROM_CREATURES: LayerSpec = LayerSpec {
    affected: this(),
    condition: None,
    modifications: &[Modification::AddProtection(Protection::From(
        SourceClass::Creatures,
    ))],
};
/// A 2/4 with protection from creatures.
static CHAPLAIN: CardDef = card(
    "Test Chaplain",
    &[body(
        2,
        4,
        Keywords::NONE,
        &[Ability::static_ability(&FROM_CREATURES)],
    )],
);

/// A 2/5: "Whenever this creature deals damage, you gain 1 life." and "Whenever this creature
/// deals combat damage to a player, you gain 10 life."
static WATCHER: CardDef = card(
    "Test Watcher",
    &[body(
        2,
        5,
        Keywords::NONE,
        &[
            Ability::triggered(&Trigger::DEALS_DAMAGE).effect(&gain_life(you(), 1)),
            Ability::triggered(&Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER)
                .effect(&gain_life(you(), 10)),
        ],
    )],
);

/// A 2/2: "When this creature enters, you may have it fight target creature."
static HARPOONER: CardDef = card(
    "Test Harpooner",
    &[body(
        2,
        2,
        Keywords::NONE,
        &[Ability::triggered(&Trigger::ENTERS)
            .targeting(ANY_CREATURE)
            .effect(&may(you(), &fight(this(), target())))],
    )],
);

/// A noncreature artifact: "{0}: This fights target creature." It is no creature, so it never
/// fights.
static RACK: CardDef = CardDef {
    name: "Test Rack",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::activated(Cost::NONE)
            .targeting(ANY_CREATURE)
            .effect(&fight(this(), target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

const PREY_TARGETS: &[TargetSpec] = &[
    TargetSpec::one(TargetKind::Permanent, UNTAPPED_CREATURE),
    TargetSpec::one(TargetKind::Permanent, CREATURE),
];
/// "Target untapped creature fights target creature."
static PREY: CardDef = card(
    "Test Prey",
    &[sorcery(&[Ability::spell()
        .targeting(PREY_TARGETS)
        .effect(&fight(target(), nth_target(1)))])],
);
/// "Target creature fights itself."
static ALONE: CardDef = card(
    "Test Alone",
    &[sorcery(&[Ability::spell()
        .targeting(ANY_CREATURE)
        .effect(&fight(target(), target()))])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND, &BEAR, &WALL, &GIANT, &ZERO, &WEAK, &ADDER, &LINK, &IDOL, &CHAPLAIN, &WATCHER,
    &HARPOONER, &RACK, &PREY, &ALONE,
]);

fn game() -> Game {
    Game::with(
        &CARDS,
        &[
            (12, LAND.name),
            (2, BEAR.name),
            (2, WALL.name),
            (1, GIANT.name),
            (1, ZERO.name),
            (1, WEAK.name),
            (1, ADDER.name),
            (1, LINK.name),
            (1, IDOL.name),
            (1, CHAPLAIN.name),
            (1, WATCHER.name),
            (1, HARPOONER.name),
            (1, RACK.name),
            (2, PREY.name),
            (1, ALONE.name),
        ],
        Profile::EXACT,
    )
}

/// The starting player's `mine` and the opponent's `theirs`, on the battlefield.
fn put(g: &mut Game, mine: &str, theirs: &str) -> (Slot, Slot) {
    let (me, them) = (g.me, g.them);
    (
        g.give(me, mine, Zone::Battlefield),
        g.give(them, theirs, Zone::Battlefield),
    )
}

/// Casts the starting player's free `spell`, choosing `targets` in order, and leaves it on the
/// stack with its caster holding priority.
fn cast_at(g: &mut Game, spell: &str, targets: &[Slot]) {
    let me = g.me;
    let spell = g.give(me, spell, Zone::Hand);
    g.pick(cast(spell));
    choose_targets(g, targets);
}

/// Answers each target question with the next of `targets`, until priority.
fn choose_targets(g: &mut Game, targets: &[Slot]) {
    let mut targets = targets.iter();
    loop {
        let d = g.current();
        if d.kind == DecisionKind::Priority {
            break;
        }
        let next = targets.next().expect("a target for each question");
        g.choose(object_index(&d, *next).expect("the target is offered"));
    }
}

/// The damage marked on the permanent in `slot`.
fn damage(g: &Game, slot: Slot) -> u64 {
    g.s.object(slot).damage().to_u64()
}

/// The zone of the object in `slot`, once state-based actions are checked, as they are before
/// the next decision.
fn zone(g: &mut Game, slot: Slot) -> Zone {
    g.decide();
    g.s.object(slot).zone()
}

fn life(g: &Game) -> i64 {
    g.s.player(g.me).life().to_i64()
}

#[test]
fn each_creature_deals_damage_equal_to_its_power_to_the_other() {
    let mut g = game();
    let (wall, giant) = put(&mut g, WALL.name, GIANT.name);
    cast_at(&mut g, PREY.name, &[giant, wall]);
    g.pass_both();
    assert_eq!(damage(&g, giant), 2);
    assert_eq!(
        zone(&mut g, wall),
        Zone::Graveyard,
        "5 damage kills the 2/5"
    );
}

#[test]
fn an_illegal_target_on_resolution_means_no_damage_either_way() {
    let mut g = game();
    let (wall, giant) = put(&mut g, WALL.name, GIANT.name);
    cast_at(&mut g, PREY.name, &[wall, giant]);
    // The first target must be untapped: tapped, it is illegal (CR 608.2b).
    g.s.board().set_tapped(wall, true);
    g.pass_both();
    assert_eq!((damage(&g, wall), damage(&g, giant)), (0, 0));
}

#[test]
fn a_creature_that_left_the_battlefield_means_no_damage_either_way() {
    let mut g = game();
    let (wall, giant) = put(&mut g, WALL.name, GIANT.name);
    cast_at(&mut g, PREY.name, &[wall, giant]);
    g.s.move_object(&mut Sink::off(), giant, Zone::Graveyard, Place::Top)
        .unwrap();
    g.pass_both();
    assert_eq!(zone(&mut g, wall), Zone::Battlefield);
    assert_eq!(damage(&g, wall), 0);
}

#[test]
fn a_noncreature_fights_nothing() {
    let mut g = game();
    let (rack, wall) = put(&mut g, RACK.name, WALL.name);
    g.pick(Opt::Activate {
        slot: rack,
        ability: ObjectAbility::own(0),
    });
    choose_targets(&mut g, &[wall]);
    g.pass_both();
    assert_eq!(damage(&g, wall), 0);
}

#[test]
fn zero_and_negative_power_deal_no_damage() {
    for weakling in [ZERO.name, WEAK.name] {
        let mut g = game();
        let (weak, bear) = put(&mut g, weakling, BEAR.name);
        cast_at(&mut g, PREY.name, &[weak, bear]);
        g.pass_both();
        assert_eq!((damage(&g, weak), damage(&g, bear)), (2, 0), "{weakling}");
    }
}

#[test]
fn a_creature_that_fights_itself_is_dealt_twice_its_power() {
    let mut g = game();
    let (wall, _) = put(&mut g, WALL.name, BEAR.name);
    cast_at(&mut g, ALONE.name, &[wall]);
    g.pass_both();
    assert_eq!(damage(&g, wall), 4);
}

#[test]
fn deathtouch_kills_and_indestructible_survives() {
    let mut g = game();
    let (adder, giant) = put(&mut g, ADDER.name, GIANT.name);
    cast_at(&mut g, PREY.name, &[adder, giant]);
    g.pass_both();
    assert_eq!(zone(&mut g, giant), Zone::Graveyard);
    assert_eq!(zone(&mut g, adder), Zone::Graveyard);

    let mut g = game();
    let (idol, giant) = put(&mut g, IDOL.name, GIANT.name);
    cast_at(&mut g, PREY.name, &[idol, giant]);
    g.pass_both();
    assert_eq!(damage(&g, idol), 5);
    assert_eq!(zone(&mut g, idol), Zone::Battlefield);
}

#[test]
fn lifelink_gains_life() {
    let mut g = game();
    let before = life(&g);
    let (link, wall) = put(&mut g, LINK.name, WALL.name);
    cast_at(&mut g, PREY.name, &[link, wall]);
    g.pass_both();
    assert_eq!(life(&g), before + 2);
}

#[test]
fn protection_from_creatures_prevents_the_damage_a_creature_deals() {
    let mut g = game();
    let (chaplain, wall) = put(&mut g, CHAPLAIN.name, WALL.name);
    cast_at(&mut g, PREY.name, &[chaplain, wall]);
    g.pass_both();
    assert_eq!((damage(&g, chaplain), damage(&g, wall)), (0, 2));
}

#[test]
fn fight_damage_triggers_deals_damage_but_not_combat_damage() {
    let mut g = game();
    let before = life(&g);
    let (watcher, wall) = put(&mut g, WATCHER.name, WALL.name);
    cast_at(&mut g, PREY.name, &[watcher, wall]);
    g.pass_both();
    assert_eq!(g.s.stack().len(), 1, "only the deals-damage trigger");
    g.pass_both();
    assert_eq!(life(&g), before + 1);
}

/// Casts the Harpooner and puts its trigger on the stack aimed at `prey`.
fn harpoon(g: &mut Game, prey: Slot) -> Slot {
    let me = g.me;
    let harpooner = g.give(me, HARPOONER.name, Zone::Hand);
    g.pick(cast(harpooner));
    g.pass_both();
    choose_targets(g, &[prey]);
    harpooner
}

#[test]
fn may_have_it_fight_asks_and_declining_deals_nothing() {
    let mut g = game();
    let them = g.them;
    let wall = g.give(them, WALL.name, Zone::Battlefield);
    let harpooner = harpoon(&mut g, wall);
    g.pass_both();
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::YesNo);
    assert_eq!(d.prompt.purpose, Purpose::Fight);
    assert!(d.about.contains(harpooner) && d.about.contains(wall));
    g.pick(Opt::No);
    assert_eq!((damage(&g, harpooner), damage(&g, wall)), (0, 0));
}

#[test]
fn may_have_it_fight_asks_nothing_when_its_creature_is_gone() {
    let mut g = game();
    let them = g.them;
    let wall = g.give(them, WALL.name, Zone::Battlefield);
    let harpooner = harpoon(&mut g, wall);
    g.s.move_object(&mut Sink::off(), harpooner, Zone::Graveyard, Place::Top)
        .unwrap();
    g.pass_both();
    assert_eq!(g.current().kind, DecisionKind::Priority);
    assert_eq!(damage(&g, wall), 0);
}

#[test]
fn large_plays_the_same_fight() {
    let mut g = game();
    let (wall, giant) = put(&mut g, WALL.name, BEAR.name);
    cast_at(&mut g, PREY.name, &[wall, giant]);
    let mut large = g.s.widen();
    let mut x = Scratch::<Large>::new();
    // Neither player could do anything but pass, so neither is asked: the spell resolves, and
    // state-based actions are checked before the next decision.
    let Step::Decide(_) = next(&mut large, &g.t, &mut x, &mut Replay) else {
        panic!("the game ended");
    };
    assert!(large.stack().is_empty());
    let (wall, bear) = (LargeSlot::from(wall), LargeSlot::from(giant));
    assert_eq!(large.object(wall).damage().to_u64(), 2);
    assert_eq!(large.object(bear).zone(), Zone::Graveyard);
}
