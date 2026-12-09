//! Choosing exactly N cards from several zones at once (`Effect::ChooseCards`), and cards put
//! into libraries with each owner arranging their own (`LibraryPosition::TopAnyOrder` and
//! `LibraryPosition::BottomAnyOrder`), through test cards shaped like Doomsday ("Search your
//! library and graveyard for five cards and exile the rest. Put the chosen cards on top of your
//! library in any order.") and Terminus ("Put all creatures on the bottom of their owners'
//! libraries.").

use vellum_card::definition::Shape;
use vellum_card::effect::build::{
    choose_cards, except_those, exile, permanents, put_into_library, sequence, those,
};
use vellum_card::{
    Ability, CardDef, Cost, Face, Filter, LibraryPosition, ObjectAbility, Objects, Players,
    Purpose, Types,
};
use vellum_kernel::format::Format;
use vellum_kernel::two_player::TwoPlayerSeat as _;

use super::cast::Game;
use super::{LAND, begin};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{Event, Sink};
use crate::facade::state::{State, Zone, ZoneKey};
use crate::facade::zone::Place;
use crate::facade::{CardTable, DecisionKind, Decklist, GameTable, Opt, Profile, Scratch};

/// "Your library and graveyard", as one set.
const LIBRARY_AND_GRAVEYARD: Objects = Objects::CardsIn {
    players: &Players::You,
    zones: &[Zone::Library, Zone::Graveyard],
};

/// "Your library", for a pick of one card already in it.
const LIBRARY: Objects = Objects::CardsIn {
    players: &Players::You,
    zones: &[Zone::Library],
};

/// Doomsday's first two sentences, with the cards put on top before the rest are exiled, so
/// that "the rest" is what the instruction before did not act on.
static DOOM: CardDef = CardDef {
    name: "Test Doom",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::activated(Cost::NONE).effect(&sequence(&[
                choose_cards(Players::You, LIBRARY_AND_GRAVEYARD, 5),
                put_into_library(those(), LibraryPosition::TopAnyOrder),
                exile(except_those(&LIBRARY_AND_GRAVEYARD)),
            ])),
            Ability::activated(Cost::NONE).effect(&put_into_library(
                permanents(Filter::Types(Types::CREATURE)),
                LibraryPosition::BottomAnyOrder,
            )),
            Ability::activated(Cost::NONE).effect(&sequence(&[
                choose_cards(Players::You, LIBRARY, 1),
                put_into_library(those(), LibraryPosition::TopAnyOrder),
            ])),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A vanilla 2/2's face, which each test creature has under its own name.
const BODY: &[Face] = &[Face {
    types: Types::CREATURE,
    power: Some(2),
    toughness: Some(2),
    has_mana_cost: true,
    ..Face::EMPTY
}];

const fn creature(name: &'static str) -> CardDef {
    CardDef {
        name,
        shape: Shape::Single,
        faces: BODY,
        tokens: &[],
    }
}

static BEAR: CardDef = creature("Test Bear");
static WOLF: CardDef = creature("Test Wolf");
static ELK: CardDef = creature("Test Elk");
static OWL: CardDef = creature("Test Owl");
static FOX: CardDef = creature("Test Fox");

static CARDS: CardTable = CardTable::new(&[&LAND, &DOOM, &BEAR, &WOLF, &ELK, &OWL, &FOX]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (1, "Test Doom"),
    (2, "Test Bear"),
    (1, "Test Wolf"),
    (1, "Test Elk"),
    (1, "Test Owl"),
    (1, "Test Fox"),
];

/// A game of [`DECK`] mirrors with the Doom device on the starting player's battlefield.
fn game() -> (Game, Slot) {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let device = game.give(game.me, DOOM.name, Zone::Battlefield);
    (game, device)
}

/// A game of the shared-deck format, one library and one graveyard dealt from [`DECK`], with
/// empty hands and the Doom device on the battlefield under the starting player's control.
fn shared_game() -> (Game, Slot) {
    let t = GameTable::new(Format::SHARED_DECK, &CARDS, [DECK, &[]]).unwrap();
    let mut s = State::new(&t, 5, Profile::EXACT).unwrap();
    begin(&t, &mut s);
    let me = s.turn().starting_player();
    for p in crate::facade::ids::Seat::BOTH {
        for slot in super::fixture_slots(s.zone(ZoneKey::Of(p, Zone::Hand))) {
            (s.move_object(&mut Sink::off(), slot, Zone::Library, Place::Bottom)).unwrap();
        }
    }
    let device = named_in_library(&t, &s, me, DOOM.name);
    s.claim(device, me);
    (s.move_object(&mut Sink::off(), device, Zone::Battlefield, Place::Top)).unwrap();
    let mut game = Game {
        t,
        s,
        x: Scratch::new(),
        me,
        them: me.opponent(),
    };
    game.main(me);
    (game, device)
}

fn named_in_library(
    t: &GameTable,
    s: &State,
    player: crate::facade::ids::Seat,
    name: &str,
) -> Slot {
    *s.library(player)
        .iter()
        .find(|&&slot| s.definition_name(t, slot) == name)
        .unwrap_or_else(|| panic!("no {name} in the library"))
}

fn activate(game: &mut Game, device: Slot, index: u8) {
    game.pick(Opt::Activate {
        slot: device,
        ability: ObjectAbility::own(index),
    });
    game.pass_both();
}

/// The names of a player's library from the top down.
fn top_down(game: &Game, player: crate::facade::ids::Seat) -> Vec<&'static str> {
    let library = game.s.library(player);
    library
        .iter()
        .rev()
        .map(|&slot| game.s.definition_name(&game.t, slot))
        .collect()
}

/// The names of a player's library from the bottom up.
fn bottom_up(game: &Game, player: crate::facade::ids::Seat) -> Vec<&'static str> {
    let library = game.s.library(player);
    library
        .iter()
        .map(|&slot| game.s.definition_name(&game.t, slot))
        .collect()
}

/// The open decision, which must offer a card named `name`, answered with it.
fn pick_named(game: &mut Game, name: &str) {
    let d = game.current();
    let slot = d
        .object_candidates()
        .find(|&slot| game.s.definition_name(&game.t, slot) == name)
        .unwrap_or_else(|| panic!("{name} not offered in {d:?}"));
    game.pick_object(slot);
}

/// The open decision, which must be the arrangement asked of `player`, answered with the card
/// named `name`.
fn arrange(game: &mut Game, player: crate::facade::ids::Seat, name: &str) {
    let d = game.current();
    assert_eq!(
        (d.prompt.purpose, d.player),
        (Purpose::Arrange, player),
        "{d:?}"
    );
    pick_named(game, name);
}

/// Five cards found among a library and a graveyard: Bear, Wolf and Elk from the library, Owl
/// and Fox from the graveyard, then arranged Owl, Bear, Fox, Wolf from the top, Elk last and
/// unasked.
fn doom_with_two_in_graveyard(game: &mut Game, device: Slot) {
    let me = game.me;
    game.give(me, OWL.name, Zone::Graveyard);
    game.give(me, FOX.name, Zone::Graveyard);
    activate(game, device, 0);
    let d = game.current();
    assert_eq!(
        (d.kind, d.prompt.purpose, d.prompt.most, d.player),
        (DecisionKind::ChooseObject, Purpose::Search, 5, me),
        "an exact pick of five offers no end"
    );
    for name in [BEAR.name, OWL.name, WOLF.name, FOX.name, ELK.name] {
        pick_named(game, name);
    }
    for name in [OWL.name, BEAR.name, FOX.name, WOLF.name] {
        arrange(game, me, name);
    }
}

#[test]
fn five_cards_found_in_a_library_and_graveyard_go_on_top_in_the_order_chosen() {
    let (mut game, device) = game();
    let me = game.me;
    // All but the Owl and Fox, which go to the graveyard, and the three found with them.
    let rest = game.s.library(me).len() - 5;
    game.x = Scratch::recording();
    doom_with_two_in_graveyard(&mut game, device);

    assert_eq!(game.current().kind, DecisionKind::Priority);
    assert_eq!(
        top_down(&game, me),
        ["Test Owl", "Test Bear", "Test Fox", "Test Wolf", "Test Elk"]
    );
    assert!(game.s.graveyard(me).is_empty());
    assert_eq!(
        game.s.zone(ZoneKey::Of(me, Zone::Exile)).count() as usize,
        rest
    );
    // The rest of both zones go to exile in one batch: no other move comes between them.
    let moves: Vec<Zone> = game
        .x
        .events
        .drain()
        .filter_map(|event| match event {
            Event::ZoneChange { to, .. } => Some(to),
            _ => None,
        })
        .collect();
    let first = moves.iter().position(|&to| to == Zone::Exile).unwrap();
    assert!(
        moves[first..first + rest]
            .iter()
            .all(|&to| to == Zone::Exile)
    );
    assert!(!moves[first + rest..].contains(&Zone::Exile));
}

#[test]
fn with_four_cards_in_the_two_zones_all_four_are_found_and_none_is_exiled() {
    let (mut game, device) = game();
    let me = game.me;
    // One of each, the second Bear exiled with the lands.
    let mut keep = vec![BEAR.name, WOLF.name, ELK.name, OWL.name];
    for slot in game.s.library(me).to_vec() {
        let name = game.s.definition_name(&game.t, slot);
        if let Some(i) = keep.iter().position(|&kept| kept == name) {
            keep.remove(i);
        } else {
            (game.s)
                .move_object(&mut Sink::off(), slot, Zone::Exile, Place::Top)
                .unwrap();
        }
    }
    let exiled = game.s.zone(ZoneKey::Of(me, Zone::Exile)).count();
    game.give(me, OWL.name, Zone::Graveyard);
    activate(&mut game, device, 0);

    // Nothing to choose: the first question is the order.
    for name in [OWL.name, BEAR.name, WOLF.name] {
        arrange(&mut game, me, name);
    }
    assert_eq!(game.current().kind, DecisionKind::Priority);
    assert_eq!(
        top_down(&game, me),
        ["Test Owl", "Test Bear", "Test Wolf", "Test Elk"]
    );
    assert_eq!(game.s.zone(ZoneKey::Of(me, Zone::Exile)).count(), exiled);
}

#[test]
fn each_owner_arranges_their_own_cards_on_the_bottom_in_turn_order() {
    let (mut game, device) = game();
    let (me, them) = (game.me, game.them);
    game.give(me, BEAR.name, Zone::Battlefield);
    game.give(me, WOLF.name, Zone::Battlefield);
    game.give(them, WOLF.name, Zone::Battlefield);
    game.give(them, BEAR.name, Zone::Battlefield);
    activate(&mut game, device, 1);

    // The active player first; each has one pick, the last card left going under it.
    arrange(&mut game, me, BEAR.name);
    arrange(&mut game, them, WOLF.name);
    assert_eq!(game.current().kind, DecisionKind::Priority);
    assert_eq!(bottom_up(&game, me)[..2], ["Test Wolf", "Test Bear"]);
    assert_eq!(bottom_up(&game, them)[..2], ["Test Bear", "Test Wolf"]);
}

#[test]
fn identical_cards_and_a_lone_card_are_put_on_the_bottom_without_a_question() {
    let (mut game, device) = game();
    let (me, them) = (game.me, game.them);
    game.give(me, BEAR.name, Zone::Battlefield);
    game.give(me, BEAR.name, Zone::Battlefield);
    game.give(them, WOLF.name, Zone::Battlefield);
    activate(&mut game, device, 1);

    assert_eq!(game.current().kind, DecisionKind::Priority);
    assert_eq!(bottom_up(&game, me)[..2], ["Test Bear", "Test Bear"]);
    assert_eq!(bottom_up(&game, them)[0], "Test Wolf");
}

#[test]
fn a_lone_card_chosen_from_deep_in_the_library_goes_on_top() {
    let (mut game, device) = game();
    let me = game.me;
    let bottom = game.s.library(me)[0];
    activate(&mut game, device, 2);
    game.pick_object(bottom);

    assert_eq!(game.current().kind, DecisionKind::Priority);
    assert_eq!(game.s.library(me).last(), Some(&bottom));
}

#[test]
fn the_other_player_learns_neither_the_cards_found_nor_their_order() {
    let (mut game, device) = game();
    let (me, them) = (game.me, game.them);
    game.x = Scratch::recording();
    doom_with_two_in_graveyard(&mut game, device);

    let library = game.s.library(me);
    assert_eq!(library.len(), 5);
    for &slot in library {
        assert!(game.s.knows(me, slot));
        // Not even the two that were in the graveyard, whose order would tell them apart.
        assert!(!game.s.knows(them, slot));
    }
    assert!(
        !game
            .x
            .events
            .drain()
            .any(|event| matches!(event, Event::Reveal { .. } | Event::LookedAt(_)))
    );
}

#[test]
fn in_the_shared_deck_format_the_player_searches_and_arranges_the_one_library() {
    let (mut game, device) = shared_game();
    let me = game.me;
    let owl = named_in_library(&game.t, &game.s, me, OWL.name);
    (game.s)
        .move_object(&mut Sink::off(), owl, Zone::Graveyard, Place::Top)
        .unwrap();
    assert!(!game.s.has_owner(owl));
    let rest = game.s.library(me).len() - 4;
    activate(&mut game, device, 0);
    let d = game.current();
    assert_eq!((d.prompt.purpose, d.player), (Purpose::Search, me));
    for name in [BEAR.name, OWL.name, WOLF.name, FOX.name, ELK.name] {
        pick_named(&mut game, name);
    }
    // The cards have no owner, so the player who searched arranges them all.
    for name in [FOX.name, OWL.name, ELK.name, BEAR.name] {
        arrange(&mut game, me, name);
    }

    assert_eq!(game.current().kind, DecisionKind::Priority);
    assert_eq!(
        top_down(&game, game.them),
        ["Test Fox", "Test Owl", "Test Elk", "Test Bear", "Test Wolf"]
    );
    assert!(
        game.s
            .library(me)
            .iter()
            .all(|&slot| !game.s.has_owner(slot))
    );
    assert!(game.s.graveyard(me).is_empty());
    let exile = game.s.zone(ZoneKey::Of(me, Zone::Exile))
        | game.s.zone(ZoneKey::Of(game.them, Zone::Exile));
    assert_eq!(exile.count() as usize, rest);
}
