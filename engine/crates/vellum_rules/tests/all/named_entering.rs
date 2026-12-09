//! A card name chosen as a permanent enters, among the names of cards of a kind, and the
//! spells with that name that can't be cast, as Meddling Mage's "As this creature enters,
//! choose a nonland card name. Spells with the chosen name can't be cast." A catalog of names
//! longer than one decision holds is asked a page at a time, by a permanent spell as it
//! resolves and by a land as it is played, and the game stays in the small layout.

use vellum_card::{Governed, Named, Players, Replacement, RuleChange, When};
use vellum_kernel::chosen::{ANOTHER, ChosenValue};
use vellum_kernel::format::Format;

use super::LAND;
use super::cast::{Game, cast};
use super::named::{EIGHTY, NONLAND, naming, offered};
use crate::facade::card::{Ability, CardDef, ChosenKind, Face, Purpose, Types};
use crate::facade::decision::{OPTIONS, Opt};
use crate::facade::layout::Small;
use crate::facade::state::Zone;
use crate::facade::{CardTable, GameTable, Profile, Scratch, State};
use vellum_kernel::two_player::TwoPlayerSeat as _;

/// "Spells with the chosen name can't be cast."
static CANT_CAST_NAMED: RuleChange = RuleChange {
    players: Players::EachPlayer,
    what: Governed::CastNamed(Named::Chosen),
    when: When::Never,
};

/// Meddling Mage's text, as a creature with no cost.
static MAGE: CardDef = vellum_card::definition::card(
    "Test Mage",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .abilities(&[
            Ability::replacing(&Replacement::choose_name_as_enters_among(&NONLAND)),
            Ability::rule_change(&CANT_CAST_NAMED),
        ])],
);

/// A land that chooses a nonland card name as it enters, and stops spells with that name.
static WARD: CardDef = vellum_card::definition::card(
    "Test Ward",
    &[Face::EMPTY.types(Types::LAND).abilities(&[
        Ability::replacing(&Replacement::choose_name_as_enters_among(&NONLAND)),
        Ability::rule_change(&CANT_CAST_NAMED),
    ])],
);

static CARDS: [&CardDef; 83] = {
    let mut all: [&CardDef; 83] = [&LAND; 83];
    all[1] = &MAGE;
    all[2] = &WARD;
    let mut i = 0;
    while i < EIGHTY.len() {
        all[3 + i] = &EIGHTY[i];
        i += 1;
    }
    all
};

static TABLE: CardTable = CardTable::new(&CARDS);

/// A deck of two Mages, two Wards, lands and forty of the eighty names, from the `first`th.
const fn forty_names(first: usize) -> [(u8, &'static str); 43] {
    let mut deck = [(1, ""); 43];
    deck[0] = (2, MAGE.name);
    deck[1] = (2, WARD.name);
    deck[2] = (4, LAND.name);
    let mut i = 0;
    while i < 40 {
        deck[3 + i] = (1, EIGHTY[first + i].name);
        i += 1;
    }
    deck
}

const FIRST_FORTY: [(u8, &str); 43] = forty_names(0);
const LAST_FORTY: [(u8, &str); 43] = forty_names(40);

/// A game of the two decks of forty names each, eighty-one nonland names in all, at the
/// precombat main phase of the player with the first forty, and the nonland names in the
/// order the catalog offers them.
fn game() -> (Game, Vec<String>) {
    let t = GameTable::new(Format::CONSTRUCTED, &TABLE, [&FIRST_FORTY, &LAST_FORTY]).unwrap();
    let catalog: Vec<String> = ChosenValue::<Small>::candidates(&t, ChosenKind::CardName)
        .filter(|&n| n != ANOTHER)
        .map(|n| {
            ChosenValue::<Small>::of_number(ChosenKind::CardName, n)
                .unwrap()
                .name(&t)
        })
        .filter(|name| name != LAND.name && name != WARD.name)
        .collect();
    assert_eq!(catalog.len(), 81, "the Mage and the eighty");
    let mut s: State<Small> = State::new(&t, 5, Profile::EXACT).unwrap();
    super::begin(&t, &mut s);
    let me = crate::facade::Seat::BOTH
        .into_iter()
        .find(|&seat| {
            let library = s.zone(crate::facade::state::ZoneKey::Of(seat, Zone::Library));
            super::fixture_slots(library).any(|slot| s.definition_name(&t, slot) == EIGHTY[0].name)
        })
        .unwrap();
    let mut game = Game {
        t,
        s,
        x: Scratch::new(),
        me,
        them: me.opponent(),
    };
    game.main(me);
    (game, catalog)
}

/// Answers the first page with "another card", checking that it offers the catalog's first
/// names and no land's, then names `name` on the second page, which offers the rest.
fn name_on_the_second_page(game: &mut Game, catalog: &[String], name: &str) {
    let d = game.current();
    assert_eq!(d.prompt.purpose, Purpose::CardNameOfKind);
    let first = offered(&game.t, &d);
    assert_eq!(first.len(), OPTIONS);
    assert_eq!(first[..OPTIONS - 1], catalog[..OPTIONS - 1]);
    assert_eq!(first.last().map(String::as_str), Some("Another card"));
    game.choose(naming(&game.t, &d, "Another card"));

    let d = game.current();
    assert_eq!(d.prompt.purpose, Purpose::CardNameOfKind, "the second page");
    let second = offered(&game.t, &d);
    assert_eq!(second[..second.len() - 1], catalog[OPTIONS - 1..]);
    assert_eq!(second.last().map(String::as_str), Some("Another card"));
    for land in [LAND.name, WARD.name] {
        assert!(!second.iter().any(|n| n == land), "{land} is offered");
    }
    game.choose(naming(&game.t, &d, name));
}

/// The opponent may cast a card of `other`'s name and not one of the name chosen.
fn only_the_chosen_name_is_stopped(game: &mut Game, chosen: &str, other: &str) {
    let them = game.them;
    let stopped = game.give(them, chosen, Zone::Hand);
    let free = game.give(them, other, Zone::Hand);
    game.main(them);
    assert!(!game.offers_cast(stopped), "{chosen} can't be cast");
    assert!(game.offers_cast(free), "{other} can be cast");
}

#[test]
fn a_permanent_names_a_nonland_card_from_a_long_catalog_in_pages() {
    let (mut game, catalog) = game();
    let late = EIGHTY[79].name;
    let mage = game.give(game.me, MAGE.name, Zone::Hand);
    game.pick(cast(mage));
    game.pass_both();
    name_on_the_second_page(&mut game, &catalog, late);
    assert_eq!(game.s.object(mage).zone(), Zone::Battlefield);
    only_the_chosen_name_is_stopped(&mut game, late, EIGHTY[40].name);
}

#[test]
fn a_played_land_names_a_nonland_card_from_a_long_catalog_in_pages() {
    let (mut game, catalog) = game();
    let late = EIGHTY[79].name;
    let ward = game.give(game.me, WARD.name, Zone::Hand);
    game.pick(Opt::PlayLand(ward));
    name_on_the_second_page(&mut game, &catalog, late);
    assert_eq!(game.s.object(ward).zone(), Zone::Battlefield);
    only_the_chosen_name_is_stopped(&mut game, late, EIGHTY[40].name);
}
