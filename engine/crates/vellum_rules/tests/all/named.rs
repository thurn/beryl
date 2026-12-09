//! A card name chosen among the names of cards of a kind, and the cards with that name
//! (`Effect::ChooseValue` with `among`, `Filter::HasChosenName`), as Cabal Therapy's "Choose a
//! nonland card name, then target player reveals their hand and discards all cards with that
//! name." A catalog of names longer than one decision holds is asked a page at a time.

use vellum_card::effect::build::{
    cards_in, choose_name_among, discard_cards, hand_of, reveal, sequence, target_player, you,
};
use vellum_card::{ChosenKind, Filter};
use vellum_kernel::chosen::{ANOTHER, ChosenValue};
use vellum_kernel::format::Format;

use super::cast::{Game, cast};
use super::{LAND, SPELL_A, SPELL_B};
use crate::facade::card::{Ability, CardDef, Face, Purpose, TargetSpec, Types};
use crate::facade::decision::OPTIONS;
use crate::facade::layout::Small;
use crate::facade::replacement::event::Sink;
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::zone::Place;
use crate::facade::{
    CardTable, Choice, Decision, Decklist, GameTable, Opt, Profile, Scratch, State,
};
use vellum_kernel::two_player::TwoPlayerSeat as _;

pub(super) const NONLAND: Filter = Filter::Not(&Filter::Types(Types::LAND));

/// Cabal Therapy's text, as a sorcery with no cost.
static THERAPY: CardDef = vellum_card::definition::card(
    "Test Therapy",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::opponent())
            .effect(&sequence(&[
                choose_name_among(you(), &NONLAND),
                reveal(hand_of(&target_player())),
                discard_cards(cards_in(
                    Zone::Hand,
                    &target_player(),
                    Filter::HasChosenName,
                )),
            ]))])],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &SPELL_A, &SPELL_B, &THERAPY]);
const DECK: &Decklist = &[
    (12, LAND.name),
    (3, SPELL_A.name),
    (3, SPELL_B.name),
    (2, THERAPY.name),
];

/// The names `d` offers, in its order.
pub(super) fn offered(t: &GameTable, d: &Decision) -> Vec<String> {
    (0..d.len() as u16)
        .map(|i| match d.candidates.option(Choice(i)) {
            Some(Opt::Number(n)) => ChosenValue::<Small>::of_number(ChosenKind::CardName, n)
                .unwrap()
                .name(t),
            other => panic!("a catalog offers numbers, not {other:?}"),
        })
        .collect()
}

/// The choice of `d` that offers the name `name`.
pub(super) fn naming(t: &GameTable, d: &Decision, name: &str) -> Choice {
    let at = offered(t, d).iter().position(|n| n == name);
    Choice(u16::try_from(at.unwrap_or_else(|| panic!("{name} is not offered"))).unwrap())
}

/// Casts Therapy on the other player and passes until it asks for a name.
fn cast_therapy(game: &mut Game) -> Decision {
    let therapy = game.give(game.me, THERAPY.name, Zone::Hand);
    game.pick(cast(therapy));
    game.pass_both();
    let d = game.current();
    assert_eq!(
        (d.prompt.purpose, d.player),
        (Purpose::CardNameOfKind, game.me)
    );
    d
}

#[test]
fn only_the_names_of_nonland_cards_are_offered() {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let d = cast_therapy(&mut game);
    let mut names = offered(&game.t, &d);
    assert_eq!(
        names.pop().as_deref(),
        Some("Another card"),
        "another card is last"
    );
    names.sort();
    assert_eq!(names, [SPELL_A.name, SPELL_B.name, THERAPY.name]);
}

#[test]
fn every_card_with_the_chosen_name_is_discarded_and_no_other() {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let them = game.them;
    let named = [SPELL_A.name, SPELL_A.name].map(|name| game.give(them, name, Zone::Hand));
    let others = [SPELL_B.name, LAND.name].map(|name| game.give(them, name, Zone::Hand));
    let d = cast_therapy(&mut game);
    for &slot in named.iter().chain(&others) {
        assert!(
            !game.s.knows(game.me, slot),
            "the hand is revealed after the name"
        );
    }
    game.choose(naming(&game.t, &d, SPELL_A.name));
    assert!(game.s.stack().is_empty(), "Therapy resolved");
    for slot in named {
        assert_eq!(game.s.object(slot).zone(), Zone::Graveyard);
    }
    for slot in others {
        assert_eq!(game.s.object(slot).zone(), Zone::Hand);
        assert!(game.s.knows(game.me, slot), "the whole hand was revealed");
    }
}

#[test]
fn naming_another_card_discards_nothing() {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let them = game.them;
    let hand = [SPELL_A.name, SPELL_B.name].map(|name| game.give(them, name, Zone::Hand));
    let d = cast_therapy(&mut game);
    game.choose(naming(&game.t, &d, "Another card"));
    assert!(game.s.stack().is_empty());
    for slot in hand {
        assert_eq!(game.s.object(slot).zone(), Zone::Hand);
    }
}

/// A nonland card of its own name, which only sits in a library.
const fn named(name: &'static str) -> CardDef {
    const SORCERY: &[Face] = &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)];
    vellum_card::definition::card(name, SORCERY)
}

pub(super) static EIGHTY: [CardDef; 80] = [
    named("Test Name 00"),
    named("Test Name 01"),
    named("Test Name 02"),
    named("Test Name 03"),
    named("Test Name 04"),
    named("Test Name 05"),
    named("Test Name 06"),
    named("Test Name 07"),
    named("Test Name 08"),
    named("Test Name 09"),
    named("Test Name 10"),
    named("Test Name 11"),
    named("Test Name 12"),
    named("Test Name 13"),
    named("Test Name 14"),
    named("Test Name 15"),
    named("Test Name 16"),
    named("Test Name 17"),
    named("Test Name 18"),
    named("Test Name 19"),
    named("Test Name 20"),
    named("Test Name 21"),
    named("Test Name 22"),
    named("Test Name 23"),
    named("Test Name 24"),
    named("Test Name 25"),
    named("Test Name 26"),
    named("Test Name 27"),
    named("Test Name 28"),
    named("Test Name 29"),
    named("Test Name 30"),
    named("Test Name 31"),
    named("Test Name 32"),
    named("Test Name 33"),
    named("Test Name 34"),
    named("Test Name 35"),
    named("Test Name 36"),
    named("Test Name 37"),
    named("Test Name 38"),
    named("Test Name 39"),
    named("Test Name 40"),
    named("Test Name 41"),
    named("Test Name 42"),
    named("Test Name 43"),
    named("Test Name 44"),
    named("Test Name 45"),
    named("Test Name 46"),
    named("Test Name 47"),
    named("Test Name 48"),
    named("Test Name 49"),
    named("Test Name 50"),
    named("Test Name 51"),
    named("Test Name 52"),
    named("Test Name 53"),
    named("Test Name 54"),
    named("Test Name 55"),
    named("Test Name 56"),
    named("Test Name 57"),
    named("Test Name 58"),
    named("Test Name 59"),
    named("Test Name 60"),
    named("Test Name 61"),
    named("Test Name 62"),
    named("Test Name 63"),
    named("Test Name 64"),
    named("Test Name 65"),
    named("Test Name 66"),
    named("Test Name 67"),
    named("Test Name 68"),
    named("Test Name 69"),
    named("Test Name 70"),
    named("Test Name 71"),
    named("Test Name 72"),
    named("Test Name 73"),
    named("Test Name 74"),
    named("Test Name 75"),
    named("Test Name 76"),
    named("Test Name 77"),
    named("Test Name 78"),
    named("Test Name 79"),
];

static MANY_CARDS: [&CardDef; 82] = {
    let mut all: [&CardDef; 82] = [&LAND; 82];
    all[1] = &THERAPY;
    let mut i = 0;
    while i < EIGHTY.len() {
        all[2 + i] = &EIGHTY[i];
        i += 1;
    }
    all
};

static MANY: CardTable = CardTable::new(&MANY_CARDS);

/// A deck of Therapy, lands and forty of the eighty names, from the `first`th.
const fn forty_names(first: usize) -> [(u8, &'static str); 42] {
    let mut deck = [(1, ""); 42];
    deck[0] = (2, THERAPY.name);
    deck[1] = (6, LAND.name);
    let mut i = 0;
    while i < 40 {
        deck[2 + i] = (1, EIGHTY[first + i].name);
        i += 1;
    }
    deck
}

const FIRST_FORTY: [(u8, &str); 42] = forty_names(0);
const LAST_FORTY: [(u8, &str); 42] = forty_names(40);

/// Eighty-one nonland names (Therapy's and eighty others), more than a decision holds, in the
/// small layout: the first page offers as many as it can and "another card" to open the next,
/// and the last page offers the rest and "another card" for a name no card of the game has.
#[test]
fn a_long_list_of_names_is_asked_in_pages_in_the_small_layout() {
    let t = GameTable::new(Format::CONSTRUCTED, &MANY, [&FIRST_FORTY, &LAST_FORTY]).unwrap();
    // The nonland names in the catalog's order, and those after the first page's.
    let catalog: Vec<String> = ChosenValue::<Small>::candidates(&t, ChosenKind::CardName)
        .filter(|&n| n != ANOTHER)
        .map(|n| {
            ChosenValue::<Small>::of_number(ChosenKind::CardName, n)
                .unwrap()
                .name(&t)
        })
        .filter(|name| name != LAND.name)
        .collect();
    assert_eq!(catalog.len(), 81);
    let late = catalog[OPTIONS - 1..].to_vec();
    let mut s: State<Small> = State::new(&t, 5, Profile::EXACT).unwrap();
    super::begin(&t, &mut s);
    // The player with a card of a late name is the one Therapy is cast on.
    let holds_late = |s: &State, seat| {
        let library = s.zone(ZoneKey::Of(seat, Zone::Library));
        super::fixture_slots(library)
            .find(|&slot| late.contains(&s.definition_name(&t, slot).to_owned()))
    };
    let them = crate::facade::Seat::BOTH
        .into_iter()
        .find(|&seat| holds_late(&s, seat).is_some())
        .unwrap();
    let card = holds_late(&s, them).unwrap();
    let name = s.definition_name(&t, card).to_owned();
    s.move_object(&mut Sink::off(), card, Zone::Hand, Place::Top)
        .unwrap();
    let mut game = Game {
        t,
        s,
        x: Scratch::new(),
        me: them.opponent(),
        them,
    };
    game.main(game.me);

    let d = cast_therapy(&mut game);
    let first = offered(&game.t, &d);
    assert_eq!(first.len(), OPTIONS);
    assert_eq!(first[..OPTIONS - 1], catalog[..OPTIONS - 1]);
    assert_eq!(first.last().map(String::as_str), Some("Another card"));
    game.choose(naming(&game.t, &d, "Another card"));

    let d = game.current();
    assert_eq!(d.prompt.purpose, Purpose::CardNameOfKind, "the second page");
    let second = offered(&game.t, &d);
    assert_eq!(second[..second.len() - 1], late[..]);
    assert_eq!(second.last().map(String::as_str), Some("Another card"));

    game.choose(naming(&game.t, &d, &name));
    assert!(game.s.stack().is_empty(), "Therapy resolved");
    assert_eq!(game.s.object(card).zone(), Zone::Graveyard);
}
