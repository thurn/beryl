//! Revealing cards from the top of a library until a card of a kind is revealed, then acting
//! on every revealed card or on the one that matched.

use vellum_card::effect::build::{
    exile, gain_life, last_of_those, put_into_graveyard, reveal_until, sequence, target_player,
    those, you,
};

use super::cast::{Game, cast};
use super::{LAND, SPELL_A};
use crate::facade::card::{Ability, CardDef, Face, TargetSpec, Types};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Sink;
use crate::facade::state::Zone;
use crate::facade::zone::Place;
use crate::facade::{CardTable, Decklist, Profile};
use vellum_card::Filter;

/// Balustrade Spy's shape: "target player reveals cards from the top of their library until
/// they reveal a land card, then puts those cards into their graveyard", and a life gained
/// after, which shows that the effect went on.
static SPY: CardDef = vellum_card::definition::card(
    "Test Reveal Spy",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::opponent())
            .effect(&sequence(&[
                reveal_until(target_player(), Filter::Types(Types::LAND)),
                put_into_graveyard(those()),
                gain_life(you(), 1),
            ]))])],
);

/// Treats the matching card apart from the rest: "reveal cards from the top of your library
/// until you reveal a land card. Exile that card."
static DRUID: CardDef = vellum_card::definition::card(
    "Test Reveal Druid",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&sequence(&[
            reveal_until(you(), Filter::Types(Types::LAND)),
            exile(last_of_those()),
        ]))])],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &SPELL_A, &SPY, &DRUID]);

const DECK: &Decklist = &[
    (20, LAND.name),
    (20, SPELL_A.name),
    (1, SPY.name),
    (1, DRUID.name),
];

/// Sixty cards and no land among them, a full library in [`crate::facade::Small`].
const NO_LANDS: &Decklist = &[(59, SPELL_A.name), (1, SPY.name)];

/// Puts a spell, then a spell, then a land on top of `player`'s library, and returns them top
/// first, with the card under them.
fn land_third_from_top(g: &mut Game, player: crate::facade::ids::Seat) -> ([Slot; 3], Slot) {
    let under = g.on_top(player, SPELL_A.name);
    let land = g.on_top(player, LAND.name);
    let second = g.on_top(player, SPELL_A.name);
    let first = g.on_top(player, SPELL_A.name);
    ([first, second, land], under)
}

#[test]
fn every_card_down_to_the_land_is_revealed_and_put_into_the_graveyard() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let (me, them) = (g.me, g.them);
    let spy = g.give(me, SPY.name, Zone::Hand);
    let (revealed, under) = land_third_from_top(&mut g, them);

    g.pick(cast(spy));
    g.pass_both();

    for card in revealed {
        assert_eq!(g.s.object(card).zone(), Zone::Graveyard);
    }
    assert_eq!(g.s.object(under).zone(), Zone::Library);
    assert_eq!(g.s.library_cards_from_top(them).next(), Some(under));
    assert_eq!(g.s.player(me).life(), 21);
}

#[test]
fn the_land_is_the_last_card_revealed_and_the_one_that_matched() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let druid = g.give(me, DRUID.name, Zone::Hand);
    let ([first, second, land], under) = land_third_from_top(&mut g, me);

    g.pick(cast(druid));
    g.pass_both();

    assert_eq!(g.s.object(land).zone(), Zone::Exile);
    for card in [first, second, under] {
        assert_eq!(g.s.object(card).zone(), Zone::Library);
    }
}

#[test]
fn a_library_without_a_land_is_revealed_whole_and_put_into_the_graveyard() {
    let mut g = Game::with(&CARDS, NO_LANDS, Profile::EXACT);
    let (me, them) = (g.me, g.them);
    let spy = g.give(me, SPY.name, Zone::Hand);
    // A hand of no lands was sent back while the game began: it goes back into the library.
    for card in g.s.graveyard(them).to_vec() {
        g.s.move_object(&mut Sink::off(), card, Zone::Library, Place::Bottom)
            .unwrap();
    }
    let library: Vec<_> = g.s.library_cards_from_top(them).collect();
    assert_eq!(library.len(), 60);

    g.pick(cast(spy));
    g.pass_both();

    assert_eq!(g.s.outcome(), None);
    assert_eq!(g.s.library_cards_from_top(them).next(), None);
    for &card in &library {
        assert_eq!(g.s.object(card).zone(), Zone::Graveyard);
    }
    assert_eq!(g.s.player(me).life(), 21);
}

#[test]
fn an_empty_library_reveals_nothing_and_the_effect_goes_on() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let (me, them) = (g.me, g.them);
    let spy = g.give(me, SPY.name, Zone::Hand);
    let library: Vec<_> = g.s.library_cards_from_top(them).collect();
    for card in library {
        g.s.move_object(&mut Sink::off(), card, Zone::Exile, Place::Top)
            .unwrap();
    }

    g.pick(cast(spy));
    g.pass_both();

    assert!(g.s.stack().is_empty());
    assert_eq!(g.s.outcome(), None);
    assert!(g.s.graveyard(them).is_empty());
    assert_eq!(g.s.player(me).life(), 21);
}

#[test]
fn both_players_see_every_revealed_card() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let (me, them) = (g.me, g.them);
    let druid = g.give(me, DRUID.name, Zone::Hand);
    let (revealed, under) = land_third_from_top(&mut g, me);
    for card in revealed {
        assert!(!g.s.knows(them, card));
    }

    g.pick(cast(druid));
    g.pass_both();

    for card in revealed {
        assert!(g.s.knows(me, card) && g.s.knows(them, card));
    }
    assert!(!g.s.knows(them, under));
}
