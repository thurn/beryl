//! Lore counter changes that cannot be set up with the implemented card pool.

use vellum_card::prelude::{
    add_counters, exile, gain_life, return_transformed_under, sequence, target, this, those, you,
};
use vellum_card::{Ability, CardDef, Face, Subtype, SubtypeWords, Subtypes, Types};
use vellum_kernel::format::Format;

use super::events::find;
use crate::facade::card::{CardShape, FaceIx, TargetSpec};
use crate::facade::filter::Filter;
use crate::facade::game::Game;
use crate::facade::ids::{Seat, Slot};
use crate::facade::replacement::event::Sink;
use crate::facade::state::{CounterKind, TurnStep, Zone};
use crate::facade::{CardTable, GameTable, Profile, Scratch, State};

static SAGA: CardDef = CardDef {
    name: "Test Saga",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Saga])),
        abilities: &[
            Ability::chapters::<1, 2>().effect(&gain_life(you(), 1)),
            Ability::chapter(3)
                .target(&TargetSpec::permanent(Filter::Any))
                .effect(&add_counters(target(), CounterKind::PlusOne, 1)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&SAGA, &super::LAND]);

fn setup(lore: u8) -> (GameTable, State, Slot) {
    let deck = [(20, super::LAND.name), (1, SAGA.name)];
    let table = GameTable::new(Format::CONSTRUCTED, &CARDS, [&deck, &deck]).unwrap();
    let mut state = State::new(&table, 3, Profile::EXACT).unwrap();
    state.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    let saga = find(&state, &table, Seat::P0, SAGA.name);
    state.board().place(saga, Zone::Battlefield).unwrap();
    let object = state.current(state.object_ref(saga)).unwrap();
    if lore > 0 {
        let _ = state
            .add_counters(object, CounterKind::Lore, lore, false)
            .unwrap();
    }
    (table, state, saga)
}

#[test]
fn removing_lore_does_not_trigger_but_adding_it_back_does() {
    let (table, mut state, saga) = setup(2);
    let object = state.permanent_at(saga).unwrap();
    let mut sink = Sink::off();
    let mut game = Game::new(&mut state, &table, &mut sink);
    crate::facade::zones::counters::remove(&mut game, object, CounterKind::Lore, 1).unwrap();
    assert!(game.state().triggers().is_empty());
    crate::facade::zones::counters::add(&mut game, object, CounterKind::Lore, 1, true).unwrap();
    assert_eq!(game.state().triggers().len(), 1);
    assert_eq!(game.state().counters_of(saga, CounterKind::Lore), 2);
}

#[test]
fn two_lore_counters_cross_both_chapters_in_one_range() {
    let (table, mut state, saga) = setup(0);
    let object = state.permanent_at(saga).unwrap();
    let mut sink = Sink::off();
    let mut game = Game::new(&mut state, &table, &mut sink);
    crate::facade::zones::counters::add(&mut game, object, CounterKind::Lore, 2, true).unwrap();
    assert_eq!(
        game.state()
            .triggers()
            .iter()
            .map(|trigger| trigger.info.amount)
            .collect::<Vec<_>>(),
        [1, 2],
    );
    assert_eq!(game.state().counters_of(saga, CounterKind::Lore), 2);
}

#[test]
fn a_final_chapter_waiting_for_targets_prevents_sacrifice() {
    let (table, mut state, saga) = setup(1);
    let object = state.permanent_at(saga).unwrap();
    let mut sink = Sink::off();
    let mut game = Game::new(&mut state, &table, &mut sink);
    crate::facade::zones::counters::add(&mut game, object, CounterKind::Lore, 2, true).unwrap();
    assert_eq!(state.triggers().len(), 2);
    assert_eq!(
        crate::facade::stack::trigger::next_to_stack(&state, &table)
            .unwrap()
            .1
            .as_slice()
            .len(),
        2
    );
    assert!(!crate::facade::sba::check(&mut state, &table, &mut sink).unwrap());
    assert!(state.permanent_at(saga).is_some());
}

static TRANSFORMING_SAGA: CardDef = vellum_card::card_with_shape(
    "Test Transforming Saga",
    CardShape::Transforming,
    &[
        Face {
            types: Types::ENCHANTMENT,
            subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Saga])),
            abilities: &[Ability::chapter(3).effect(&sequence(&[
                exile(this()),
                return_transformed_under(those(), you()),
            ]))],
            has_mana_cost: true,
            ..Face::EMPTY
        },
        Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .named("Test Back Face")
            .types(Types::CREATURE)
            .power_toughness(2, 2)
            .for_shape(CardShape::Transforming, FaceIx::BACK),
    ],
);

fn transforming_saga() -> (GameTable, State, Slot) {
    static CARDS: CardTable = CardTable::new(&[&TRANSFORMING_SAGA, &super::LAND]);
    let deck = [(20, super::LAND.name), (1, TRANSFORMING_SAGA.name)];
    let table = GameTable::new(Format::CONSTRUCTED, &CARDS, [&deck, &deck]).unwrap();
    let mut state = State::new(&table, 3, Profile::EXACT).unwrap();
    state.board().begin_at(1, Seat::P1, TurnStep::PrecombatMain);
    let saga = find(&state, &table, Seat::P0, TRANSFORMING_SAGA.name);
    state.board().place(saga, Zone::Battlefield).unwrap();
    (table, state, saga)
}

fn resolve_final_chapter(table: &GameTable, state: &mut State, saga: Slot) {
    let mut scratch = Scratch::new();
    state
        .board()
        .set_counters(saga, CounterKind::Lore, 2)
        .unwrap();
    crate::facade::continuous::layers::refresh(state, table, &mut scratch.events).unwrap();
    crate::facade::saga::advance(state, table, &mut scratch.events, Seat::P1).unwrap();
    assert_eq!(state.triggers().len(), 1);
    super::events::resolve_all(table, state, &mut scratch);
}

#[test]
fn a_stolen_saga_returns_transformed_under_its_chapter_ability_controller() {
    let (table, mut state, saga) = transforming_saga();
    state.board().set_controller(saga, Seat::P1);
    let original = state.object_ref(saga);

    resolve_final_chapter(&table, &mut state, saga);

    let permanent = state.object(saga);
    assert_eq!(
        (permanent.zone(), permanent.face()),
        (Zone::Battlefield, FaceIx::BACK)
    );
    assert_eq!(state.controller(saga), Seat::P1);
    assert_eq!(permanent.owner(), Some(Seat::P0));
    assert!(!state.is_current(original));
}

#[test]
fn a_single_faced_saga_copy_stays_in_exile_after_its_final_chapter() {
    let (table, mut state, saga) = transforming_saga();
    let copy = find(&state, &table, Seat::P1, super::LAND.name);
    state.board().place(copy, Zone::Battlefield).unwrap();
    let values = state.copiable(saga);
    state
        .enter_as_copy(state.permanent_at(copy).unwrap(), values)
        .unwrap();

    resolve_final_chapter(&table, &mut state, copy);

    assert_eq!(state.object(copy).zone(), Zone::Exile);
    assert_eq!(state.object(copy).owner(), Some(Seat::P1));
    assert_eq!(state.definition_name(&table, copy), super::LAND.name);
    assert_eq!(state.object(saga).face(), FaceIx::FRONT);
}
