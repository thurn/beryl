//! Hideaway: a land that, as it enters, looks at the top four cards of its controller's
//! library and exiles one face down, linked to itself, and whose other ability plays that card
//! for free once some library has twenty or fewer cards in it, as Shelldock Isle does. A land
//! card is played with the turn's land play, during its controller's turn only.

use vellum_card::effect::build::{if_then, library_of, may_play_free, you};
use vellum_card::{Amount, Comparison, Condition, Cost, CostPart, Effect, FaceIx, Objects};

use super::LAND;
use super::cast::{Game, cast, index_of, object_index};
use crate::facade::card::{Ability, CardDef, Face, ManaCost, Players, Types};
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::{TurnStep, Zone};
use crate::facade::zone::Place;
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile};

/// "The number of cards in your library", read for each player in their place.
const LIBRARY_SIZE: Amount = Amount::Count(&library_of(&Players::You));

/// "If a library has twenty or fewer cards in it."
const A_LIBRARY_HAS_TWENTY_OR_FEWER: Condition = Condition::Compare(
    Amount::Fewest(Players::EachPlayer, &LIBRARY_SIZE),
    Comparison::AtMost,
    Amount::Fixed(20),
);

/// "You may play the exiled card without paying its mana cost if a library has twenty or
/// fewer cards in it."
const PLAY_HIDDEN: Effect = if_then(
    A_LIBRARY_HAS_TWENTY_OR_FEWER,
    &may_play_free(you(), Objects::ExiledWithThis),
);

/// A land with hideaway 4 and "{T}: You may play the exiled card ...". It enters untapped,
/// so the tests can use it at once.
static HIDEOUT: CardDef = CardDef {
    name: "Test Hideout",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::LAND,
        abilities: &[
            Ability::hideaway(4),
            Ability::activated(Cost::of_parts(&[CostPart::TAP])).effect(&PLAY_HIDDEN),
        ],
        ..Face::EMPTY
    }],
};

/// A creature of {5}{W}{W}, more than anything in the tests pays for.
static GIANT: CardDef = CardDef {
    name: "Test Giant",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::new(5, [2, 0, 0, 0, 0, 0]),
        types: Types::CREATURE,
        power: Some(7),
        toughness: Some(7),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &HIDEOUT, &GIANT]);
const DECK: &Decklist = &[(24, "Test Land"), (3, "Test Hideout"), (3, "Test Giant")];

/// Puts cards from the bottom of `player`'s library into their graveyard until it holds
/// `size` cards.
fn shrink(g: &mut Game, player: Seat, size: usize) {
    while g.s.library(player).len() > size {
        let slot = g.s.library(player)[0];
        g.s.move_object(
            &mut crate::facade::replacement::event::Sink::off(),
            slot,
            Zone::Graveyard,
            Place::Top,
        )
        .unwrap();
    }
}

/// The ability of the hideout in `slot` that plays the hidden card.
fn play_ability(slot: Slot) -> Opt {
    Opt::Activate {
        slot,
        ability: vellum_card::ObjectAbility::own(1),
    }
}

/// A game in which the first player has played a hideout from their hand with `hidden` on top
/// of their library above three lands, and hideaway exiled `hidden`. Returns the game, the
/// hideout and the hidden card.
fn hidden(hidden: &str) -> (Game, Slot, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let hideout = g.give(g.me, HIDEOUT.name, Zone::Hand);
    for _ in 0..3 {
        g.on_top(g.me, LAND.name);
    }
    let card = g.on_top(g.me, hidden);
    g.pick(Opt::PlayLand(hideout));
    g.pass_both();
    let d = g.decide();
    if let Some(c) = object_index(&d, card) {
        g.choose(c);
    }
    assert_eq!(g.s.object(card).zone(), Zone::Exile);
    (g, hideout, card)
}

/// Whether the open decision is an offer to play or cast the hidden card.
fn offered(g: &mut Game) -> bool {
    g.current().kind == DecisionKind::CastOffer
}

#[test]
fn hideaway_exiles_the_chosen_card_face_down_and_only_its_controller_knows_it() {
    let (g, _, giant) = hidden(GIANT.name);
    assert_eq!(g.s.object(giant).face(), FaceIx::DOWN);
    let knows = g.s.who_knows(giant);
    assert!(knows.contains(g.me));
    assert!(!knows.contains(g.them));
    // Thirty cards, less the hideout and the hidden card: the other three went back.
    assert_eq!(g.s.library(g.me).len(), 28);
}

#[test]
fn with_more_than_twenty_cards_in_every_library_the_ability_does_nothing() {
    let (mut g, hideout, giant) = hidden(GIANT.name);
    let player = g.me;
    shrink(&mut g, player, 21);
    let player = g.them;
    shrink(&mut g, player, 21);
    g.pick(play_ability(hideout));
    g.pass_both();
    assert!(!offered(&mut g));
    assert_eq!(g.s.object(giant).zone(), Zone::Exile);
    assert_eq!(g.s.object(giant).face(), FaceIx::DOWN);
}

#[test]
fn twenty_cards_in_the_opponents_library_lets_the_hidden_spell_be_cast_free() {
    let (mut g, hideout, giant) = hidden(GIANT.name);
    let player = g.them;
    shrink(&mut g, player, 20);
    g.pick(play_ability(hideout));
    g.pass_both();
    g.pick(cast(giant));
    g.pass_both();
    assert_eq!(g.s.object(giant).zone(), Zone::Battlefield);
    assert_eq!(g.s.object(giant).face(), FaceIx::FRONT);
}

#[test]
fn a_hidden_land_is_played_with_a_land_play_left_in_its_controllers_turn() {
    let (mut g, hideout, land) = hidden(LAND.name);
    let player = g.me;
    shrink(&mut g, player, 20);
    // Playing the hideout used the turn's land play.
    g.s.board().set_lands_played(g.me, 0);
    g.pick(play_ability(hideout));
    g.pass_both();
    let d = g.decide();
    assert!(index_of(&d, cast(land)).is_none(), "a land is never cast");
    g.pick(Opt::PlayLand(land));
    assert_eq!(g.s.object(land).zone(), Zone::Battlefield);
    assert_eq!(g.s.controller(land), g.me);
    assert_eq!(g.s.player(g.me).lands_played(), 1);
}

#[test]
fn a_hidden_land_stays_exiled_without_a_land_play_left() {
    let (mut g, hideout, land) = hidden(LAND.name);
    let player = g.me;
    shrink(&mut g, player, 20);
    assert_eq!(g.s.player(g.me).lands_played(), 1);
    g.pick(play_ability(hideout));
    g.pass_both();
    assert!(!offered(&mut g));
    assert_eq!(g.s.object(land).zone(), Zone::Exile);
}

#[test]
fn a_hidden_land_stays_exiled_in_an_opponents_turn() {
    let (mut g, hideout, land) = hidden(LAND.name);
    let player = g.me;
    shrink(&mut g, player, 20);
    g.at(g.them, TurnStep::PrecombatMain);
    g.s.board().set_lands_played(g.me, 0);
    g.s.board().set_priority(g.me);
    g.pick(play_ability(hideout));
    g.pass_both();
    assert!(!offered(&mut g));
    assert_eq!(g.s.object(land).zone(), Zone::Exile);
}

#[test]
fn another_hideouts_ability_cannot_play_the_first_ones_card() {
    let (mut g, _, giant) = hidden(GIANT.name);
    let other = g.give(g.me, HIDEOUT.name, Zone::Battlefield);
    let player = g.them;
    shrink(&mut g, player, 20);
    g.pick(play_ability(other));
    g.pass_both();
    assert!(!offered(&mut g));
    assert_eq!(g.s.object(giant).zone(), Zone::Exile);
}

#[test]
fn the_hidden_card_stays_face_down_in_exile_when_the_hideout_leaves() {
    let (mut g, hideout, giant) = hidden(GIANT.name);
    g.s.move_object(
        &mut crate::facade::replacement::event::Sink::off(),
        hideout,
        Zone::Graveyard,
        Place::Top,
    )
    .unwrap();
    assert_eq!(g.s.object(giant).zone(), Zone::Exile);
    assert_eq!(g.s.object(giant).face(), FaceIx::DOWN);
    assert!(!g.s.who_knows(giant).contains(g.them));
}

#[test]
fn hideaway_with_fewer_cards_in_the_library_looks_at_all_of_them() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let hideout = g.give(g.me, HIDEOUT.name, Zone::Hand);
    let land = g.on_top(g.me, LAND.name);
    let giant = g.on_top(g.me, GIANT.name);
    let player = g.me;
    shrink(&mut g, player, 2);
    g.pick(Opt::PlayLand(hideout));
    g.pass_both();
    g.pick_object(giant);
    assert_eq!(g.s.object(giant).zone(), Zone::Exile);
    assert_eq!(g.s.library(g.me), &[land][..]);
}
