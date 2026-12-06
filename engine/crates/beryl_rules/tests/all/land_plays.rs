//! Extra land plays (`Governed::ExtraLandPlays`), as Exploration's "You may play an additional
//! land on each of your turns." makes one, and triggers on a land being played
//! (`TriggerEvent::PlaysLand`), as City of Traitors' "When you play another land", with
//! test-only cards: how many lands are offered, the land plays the payment's lookahead keeps
//! mana for, the count of land plays left, and that a land put onto the battlefield is not
//! played.

use beryl_card::prelude::{
    Ability, CardDef, Face, Filter, Governed, Players, RuleChange, Types, When, card, gain_life,
    you,
};
use beryl_card::trigger::{Subject, Trigger, TriggerEvent};

use super::LAND;
use super::cast::{BEAR, DIVER, Game, ISLAND, PONDER, cast};
use crate::facade::bitboard::Bitboard;
use crate::facade::replacement::event::{self, Entry, Reason};
use crate::facade::state::Zone;
use crate::facade::{CardTable, Decklist, Opt, Profile, land_plays_left};

/// "You may play an additional land on each of your turns."
static EXPLORER: CardDef = card(
    "Test Explorer",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::ExtraLandPlays(1),
            when: When::AsUsual,
        })])],
);

/// A land with "When you play another land, you gain 1 life."
static TRAITOR: CardDef = card(
    "Test Traitor",
    &[Face::EMPTY
        .types(Types::LAND)
        .abilities(&[Ability::triggered(
            &Trigger::of(TriggerEvent::PlaysLand, Subject::Another(Filter::Any))
                .whose(Players::You),
        )
        .effect(&gain_life(you(), 1))])],
);

static CARDS: CardTable =
    CardTable::new(&[&LAND, &ISLAND, &EXPLORER, &TRAITOR, &BEAR, &DIVER, &PONDER]);

const DECK: &Decklist = &[
    (20, "Test Land"),
    (10, "Test Island"),
    (2, "Test Explorer"),
    (2, "Test Traitor"),
    (2, "Test Bear"),
    (2, "Test Diver"),
    (2, "Test Ponder"),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Plays the land the open priority decision offers, if it offers one: identical cards in a
/// hand are offered as one.
fn play_a_land(g: &mut Game) -> bool {
    let d = g.current();
    let land =
        (0..d.len()).find_map(
            |i| match d.candidates.option(crate::facade::Choice(i as u16)) {
                Some(opt @ Opt::PlayLand(_)) => Some(opt),
                _ => None,
            },
        );
    land.is_some_and(|opt| {
        g.pick(opt);
        true
    })
}

/// How many more lands `player` may play this turn, read after the layers are current.
fn left(g: &mut Game, player: crate::facade::ids::Seat) -> u32 {
    g.current();
    land_plays_left(&g.s, &g.t, player)
}

#[test]
fn each_permanent_adds_a_land_play_and_the_count_resets_each_turn() {
    let mut g = game();
    let me = g.me;
    for _ in 0..5 {
        g.give(me, "Test Land", Zone::Hand);
    }
    g.give(me, "Test Explorer", Zone::Battlefield);
    assert!(play_a_land(&mut g) && play_a_land(&mut g));
    assert!(!play_a_land(&mut g), "one permanent allows two");

    g.give(me, "Test Explorer", Zone::Battlefield);
    assert!(play_a_land(&mut g));
    assert!(!play_a_land(&mut g), "two permanents allow three");
    assert_eq!(g.s.player(me).lands_played(), 3);

    g.s.begin_turn().unwrap();
    g.s.begin_turn().unwrap();
    g.main(me);
    assert_eq!(g.s.player(me).lands_played(), 0);
    assert!(play_a_land(&mut g) && play_a_land(&mut g));
    assert_eq!(g.s.player(me).lands_played(), 2);
}

#[test]
fn the_land_plays_left_count_the_extra_plays() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    g.give(me, "Test Land", Zone::Hand);
    assert_eq!(left(&mut g, me), 1);
    g.give(me, "Test Explorer", Zone::Battlefield);
    assert_eq!(left(&mut g, me), 2);
    // "You": the opponent's own land play is all they have.
    assert_eq!(left(&mut g, them), 1);
    assert!(play_a_land(&mut g));
    assert_eq!(left(&mut g, me), 1);
}

#[test]
fn playing_another_land_triggers_and_putting_one_onto_the_battlefield_does_not() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    g.give(me, "Test Explorer", Zone::Battlefield);
    g.give(me, "Test Explorer", Zone::Battlefield);
    // Its own play is not "another land".
    let traitor = g.give(me, "Test Traitor", Zone::Hand);
    g.pick(Opt::PlayLand(traitor));
    assert!(g.s.stack().is_empty());

    let land = g.give(me, "Test Land", Zone::Hand);
    g.pick(Opt::PlayLand(land));
    assert_eq!(g.s.stack().len(), 1, "the trigger");
    g.pass_both();
    assert_eq!(g.s.player(me).life(), 21);

    // A land an effect puts onto the battlefield was not played (CR 305.4).
    let put = g.give(me, "Test Land", Zone::Hand);
    event::move_batch(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        Bitboard::single(put),
        Zone::Battlefield,
        Reason::Effect,
        Entry::default(),
    )
    .unwrap();
    assert_eq!(g.s.object(put).zone(), Zone::Battlefield);
    assert!(g.current().kind == crate::facade::DecisionKind::Priority && g.s.stack().is_empty());

    // "You": the opponent's land play doesn't trigger it.
    g.main(them);
    let theirs = g.give(them, "Test Land", Zone::Hand);
    g.pick(Opt::PlayLand(theirs));
    assert!(g.s.stack().is_empty());
    assert_eq!(g.s.player(me).life(), 21);
}

/// Casts a {1}{U} creature in `g.me`'s main phase with a Plains and two Islands, holding an
/// Island to play, a {1}{W} creature and a {U} sorcery, with one land played and `explorer`
/// on the battlefield, and says whether the Plains stayed untapped.
fn keeps_the_plains_with_a_land_played(explorer: bool) -> bool {
    let mut g = game();
    g.s.set_profile(Profile {
        taps_mana: Some(g.me),
        ..Profile::EXACT
    });
    let diver = g.give(g.me, "Test Diver", Zone::Hand);
    g.give(g.me, "Test Island", Zone::Hand);
    g.give(g.me, "Test Bear", Zone::Hand);
    g.give(g.me, "Test Ponder", Zone::Hand);
    let plains = g.give(g.me, "Test Land", Zone::Battlefield);
    g.give(g.me, "Test Island", Zone::Battlefield);
    g.give(g.me, "Test Island", Zone::Battlefield);
    if explorer {
        g.give(g.me, "Test Explorer", Zone::Battlefield);
    }
    g.s.board().set_lands_played(g.me, 1);
    g.pick(cast(diver));
    assert_eq!(g.s.object(diver).zone(), Zone::Stack);
    !g.s.object(plains).is_tapped()
}

#[test]
fn the_payment_lookahead_counts_the_extra_land_plays() {
    // With a land play left, the Plains and the Island to play cast the {1}{W} creature, so
    // the two Islands pay; with none, an Island is kept for the sorcery.
    assert!(keeps_the_plains_with_a_land_played(true));
    assert!(!keeps_the_plains_with_a_land_played(false));
}
