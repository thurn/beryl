//! Finality counters (CR 122.1h): "If this permanent would be put into a graveyard from the
//! battlefield, exile it instead", shown with test cards.

use vellum_card::{CounterKind, Regeneration, Replacement};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::bitboard::Bitboard;
use crate::facade::card::Purpose;
use crate::facade::card::{Ability, Amount, CardDef, Effect, Face, Objects, Types};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{Reason, move_one};
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

const CREATURE: Filter = Filter::Types(Types::CREATURE);

/// A vanilla creature: it has no abilities, so its finality counter alone exiles it.
static BEAR: CardDef = vellum_card::definition::card(
    "Test Bear",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        ..Face::EMPTY
    }],
);
/// "Put a finality counter on each creature", the card that has the game read finality
/// counters at all.
static FINALE: CardDef = vellum_card::definition::card(
    "Test Finale",
    &[Face {
        has_mana_cost: true,
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&Effect::AddCounters {
            objects: Objects::All {
                zone: vellum_card::Zone::Battlefield,
                filter: CREATURE,
            },
            kind: CounterKind::Finality,
            count: Amount::Fixed(1),
        })],
        ..Face::EMPTY
    }],
);
/// "Destroy all creatures."
static WRATH: CardDef = vellum_card::definition::card(
    "Test Wrath",
    &[Face {
        has_mana_cost: true,
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&Effect::Destroy {
            objects: Objects::All {
                zone: vellum_card::Zone::Battlefield,
                filter: CREATURE,
            },
            regeneration: Regeneration::Allowed,
        })],
        ..Face::EMPTY
    }],
);
/// "If a card or token would be put into a graveyard from anywhere, exile it instead."
static REST: CardDef = vellum_card::definition::card(
    "Test Rest",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::replacing(&Replacement::put_into(
            &Filter::Any,
            Zone::Graveyard,
            Zone::Exile,
        ))])],
);
/// "If a creature would be put into a graveyard from anywhere, put it into its owner's library
/// instead."
static RECYCLE: CardDef = vellum_card::definition::card(
    "Test Recycle",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::replacing(&Replacement::put_into(
            &CREATURE,
            Zone::Graveyard,
            Zone::Library,
        ))])],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &BEAR, &FINALE, &WRATH, &REST, &RECYCLE]);

const DECK: &Decklist = &[
    (20, LAND.name),
    (3, BEAR.name),
    (1, FINALE.name),
    (1, WRATH.name),
    (1, REST.name),
    (1, RECYCLE.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// A bear on the battlefield with `n` finality counters: the starting player's if `mine`,
/// else the other player's.
fn final_bear(g: &mut Game, mine: bool, n: u8) -> Slot {
    let player = if mine { g.me } else { g.them };
    let bear = g.give(player, BEAR.name, Zone::Battlefield);
    g.s.board()
        .set_counters(bear, CounterKind::Finality, n)
        .unwrap();
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    bear
}

fn moved(g: &mut Game, slot: Slot, to: Zone, reason: Reason) {
    move_one(&mut g.s, &g.t, &mut g.x.events, slot, to, reason).unwrap();
}

/// The starting player casts the sorcery in their hand named `name`, and both players pass.
fn cast_sorcery(g: &mut Game, name: &str) {
    let spell = g.give(g.me, name, Zone::Hand);
    g.main(g.me);
    g.pick(cast(spell));
    g.pass_both();
}

#[test]
fn a_destroyed_creature_with_no_abilities_and_a_finality_counter_is_exiled() {
    let mut g = game();
    let bear = final_bear(&mut g, true, 1);
    moved(&mut g, bear, Zone::Graveyard, Reason::Destroy);
    assert_eq!(g.s.object(bear).zone(), Zone::Exile);
}

#[test]
fn a_sacrificed_creature_with_a_finality_counter_is_exiled() {
    let mut g = game();
    let bear = final_bear(&mut g, true, 1);
    moved(&mut g, bear, Zone::Graveyard, Reason::Sacrifice);
    assert_eq!(g.s.object(bear).zone(), Zone::Exile);
}

#[test]
fn finality_counters_put_by_an_effect_exile_the_creatures_a_wrath_destroys() {
    let mut g = game();
    let first = g.give(g.me, BEAR.name, Zone::Battlefield);
    let second = g.give(g.them, BEAR.name, Zone::Battlefield);
    cast_sorcery(&mut g, FINALE.name);
    assert_eq!(g.s.counters_of(first, CounterKind::Finality), 1);
    cast_sorcery(&mut g, WRATH.name);
    assert_eq!(g.s.object(first).zone(), Zone::Exile);
    assert_eq!(g.s.object(second).zone(), Zone::Exile);
}

#[test]
fn two_finality_counters_are_one_replacement() {
    let mut g = game();
    let bear = final_bear(&mut g, false, 2);
    cast_sorcery(&mut g, WRATH.name);
    assert_eq!(
        g.current().kind,
        DecisionKind::Priority,
        "no choice between the counters"
    );
    assert_eq!(g.s.object(bear).zone(), Zone::Exile);
}

#[test]
fn finality_leaves_a_move_to_the_hand_or_the_library_alone() {
    let mut g = game();
    let returned = final_bear(&mut g, true, 1);
    moved(&mut g, returned, Zone::Hand, Reason::Return);
    assert_eq!(g.s.object(returned).zone(), Zone::Hand);
    let tucked = final_bear(&mut g, true, 1);
    moved(&mut g, tucked, Zone::Library, Reason::Effect);
    assert_eq!(g.s.object(tucked).zone(), Zone::Library);
}

#[test]
fn a_card_put_into_a_graveyard_from_the_hand_is_not_exiled() {
    let mut g = game();
    let bear = final_bear(&mut g, true, 1);
    moved(&mut g, bear, Zone::Hand, Reason::Return);
    moved(&mut g, bear, Zone::Graveyard, Reason::Discard);
    assert_eq!(g.s.object(bear).zone(), Zone::Graveyard);
}

#[test]
fn with_another_exile_replacement_the_creature_is_exiled_without_a_choice() {
    let mut g = game();
    g.give(g.me, REST.name, Zone::Battlefield);
    let bear = final_bear(&mut g, false, 1);
    cast_sorcery(&mut g, WRATH.name);
    assert_eq!(
        g.current().kind,
        DecisionKind::Priority,
        "no visible choice"
    );
    assert_eq!(g.s.object(bear).zone(), Zone::Exile);
}

/// CR 616.1: "the affected object's controller ... chooses one to apply".
#[test]
fn the_creature_s_controller_chooses_between_finality_and_another_replacement() {
    let mut g = game();
    let recycle = g.give(g.me, RECYCLE.name, Zone::Battlefield);
    let bear = final_bear(&mut g, false, 1);
    let batch = Bitboard::single(bear);
    let destroy = |g: &mut Game, s: &mut crate::facade::State| {
        crate::facade::zones::move_all(
            &mut crate::facade::game::Game::new(s, &g.t, &mut g.x.events),
            batch,
            Zone::Graveyard,
            Reason::Destroy,
        )
    };
    g.x.events.asking.begin(&[], true).unwrap();
    let mut s = g.s;
    assert!(destroy(&mut g, &mut s).is_err(), "a question");
    let choice = g.x.events.asking.end().unwrap();
    assert_eq!(
        (
            choice.kind,
            choice.prompt.purpose,
            choice.player,
            choice.len()
        ),
        (DecisionKind::ChooseObject, Purpose::Replace, g.them, 2),
        "the bear's controller chooses"
    );
    for (chosen, expected) in [(bear, Zone::Exile), (recycle, Zone::Library)] {
        let mut s = g.s;
        let index = (0..2u16)
            .find(|&i| choice.candidates.option(Choice(i)) == Some(Opt::Object(chosen)))
            .expect("offered");
        g.x.events
            .asking
            .begin(&[index.try_into().unwrap()], true)
            .unwrap();
        destroy(&mut g, &mut s).unwrap();
        g.x.events.asking.end();
        assert_eq!(s.object(bear).zone(), expected);
    }
}
