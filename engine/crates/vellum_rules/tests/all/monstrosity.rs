//! Monstrosity ([CR 701.37]): counters and the monstrous designation, the abilities that
//! trigger as a permanent becomes monstrous, and the static abilities that apply while it is.
//!
//! [CR 701.37]: https://yawgatog.com/resources/magic-rules/#R70137

use vellum_card::prelude::*;

use super::LAND;
use super::cast::Game;
use crate::facade::card::ObjectAbility;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{Reason, move_one};
use crate::facade::{CardTable, Opt, Profile};

/// "{0}: Monstrosity 2. When this creature becomes monstrous, you gain X life. As long as this
/// creature is monstrous, it has hexproof." A 2/2.
static MONSTER: CardDef = card(
    "Test Monster",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(2, 2)
        .abilities(&[
            Ability::activated(Cost::NONE).effect(&monstrosity(2)),
            Ability::triggered(&Trigger::BECOMES_MONSTROUS).effect(&Effect::GainLife {
                player: you(),
                amount: Amount::X,
            }),
            Ability::static_ability(&LayerSpec {
                affected: Objects::This,
                condition: Some(Condition::Monstrous(Objects::This)),
                modifications: &[Modification::AddKeywords(Keywords::HEXPROOF)],
            }),
        ])],
);

/// "Creatures lose all abilities", as Humility's first half says.
static HUMBLING: CardDef = card(
    "Test Humbling",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::static_ability(&LayerSpec {
            affected: Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
            },
            condition: None,
            modifications: &[Modification::LoseAllAbilities],
        })])],
);

/// A vanilla 1/1, to become a copy of the monster.
static BEAR: CardDef = card(
    "Test Copying Bear",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &MONSTER, &HUMBLING, &BEAR]);
const DECK: &[(u8, &str)] = &[
    (30, LAND.name),
    (2, MONSTER.name),
    (1, HUMBLING.name),
    (1, BEAR.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Activates the monster's monstrosity ability, leaving it on the stack.
fn activate(game: &mut Game, monster: Slot) {
    game.pick(Opt::Activate {
        slot: monster,
        ability: ObjectAbility::own(0),
    });
}

/// Activates monstrosity and resolves it and anything it triggers.
fn monstrosity_resolves(game: &mut Game, monster: Slot) {
    activate(game, monster);
    game.pass_both();
    game.pass_both();
}

fn life(game: &Game) -> i64 {
    vellum_kernel::Number::to_i64(game.s.player(game.me).life())
}

/// CR 701.37a and CR 701.37c: the counters, the designation, and a "becomes monstrous"
/// trigger whose X is the monstrosity's N. The static ability gated on the designation
/// applies as the layers read the memo.
#[test]
fn monstrosity_adds_counters_marks_the_permanent_and_triggers() {
    let mut game = game();
    let monster = game.give(game.me, MONSTER.name, Zone::Battlefield);
    let before = life(&game);
    game.current();
    assert!(
        !game
            .s
            .keywords(&game.t, monster)
            .contains(Keywords::HEXPROOF)
    );

    monstrosity_resolves(&mut game, monster);

    assert!(game.s.is_monstrous(monster));
    assert_eq!(game.s.counters_of(monster, CounterKind::PlusOne), 2);
    assert_eq!(game.s.power(&game.t, monster), 4);
    assert_eq!(
        life(&game),
        before + 2,
        "the trigger's X is the monstrosity's N"
    );
    assert!(
        game.s
            .keywords(&game.t, monster)
            .contains(Keywords::HEXPROOF)
    );
}

/// CR 701.37a: "If this permanent isn't monstrous": a second activation does nothing, and
/// nothing triggers.
#[test]
fn a_monstrous_permanent_gets_nothing_from_monstrosity_again() {
    let mut game = game();
    let monster = game.give(game.me, MONSTER.name, Zone::Battlefield);
    monstrosity_resolves(&mut game, monster);
    let after_first = life(&game);

    monstrosity_resolves(&mut game, monster);

    assert_eq!(game.s.counters_of(monster, CounterKind::PlusOne), 2);
    assert_eq!(life(&game), after_first);
}

/// A permanent that leaves the battlefield before its monstrosity ability resolves does not
/// become monstrous, and its "becomes monstrous" ability does not trigger.
#[test]
fn a_permanent_that_left_does_not_become_monstrous() {
    let mut game = game();
    let monster = game.give(game.me, MONSTER.name, Zone::Battlefield);
    let before = life(&game);
    activate(&mut game, monster);
    move_one(
        &mut game.s,
        &game.t,
        &mut game.x.events,
        monster,
        Zone::Graveyard,
        Reason::Effect,
    )
    .unwrap();
    game.pass_both();
    game.pass_both();

    assert!(!game.s.is_monstrous(monster));
    assert_eq!(life(&game), before);
}

/// CR 701.37b: monstrous is not an ability, so a permanent that loses all its abilities stays
/// monstrous.
#[test]
fn losing_all_abilities_keeps_the_designation() {
    let mut game = game();
    let monster = game.give(game.me, MONSTER.name, Zone::Battlefield);
    monstrosity_resolves(&mut game, monster);
    game.give(game.me, HUMBLING.name, Zone::Battlefield);
    game.current();

    assert!(game.s.is_monstrous(monster));
    assert!(
        !game
            .s
            .keywords(&game.t, monster)
            .contains(Keywords::HEXPROOF)
    );
    assert_eq!(game.s.power(&game.t, monster), 4);
}

/// CR 701.37b: monstrous is not part of the permanent's copiable values, so a creature that
/// becomes a copy of a monstrous one is not monstrous, and has no hexproof from it.
#[test]
fn a_copy_of_a_monstrous_permanent_is_not_monstrous() {
    let mut game = game();
    let monster = game.give(game.me, MONSTER.name, Zone::Battlefield);
    monstrosity_resolves(&mut game, monster);
    let bear = game.give(game.me, BEAR.name, Zone::Battlefield);
    let values = game.s.copiable(monster);
    let bear_card = game.s.copiable(bear).record(&game.t).0;
    let permanent = game.s.permanent_at(bear).unwrap();
    game.s
        .become_copy(&game.t, bear_card, permanent, values)
        .unwrap();
    game.current();

    assert!(!game.s.is_monstrous(bear));
    assert_eq!(game.s.power(&game.t, bear), 2);
    assert!(!game.s.keywords(&game.t, bear).contains(Keywords::HEXPROOF));
}
