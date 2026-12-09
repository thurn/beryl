//! A rule change that a player "can't draw more than one card each turn"
//! (`PlayerRules::ONE_DRAW_EACH_TURN`): the draws past the first can't happen, so no
//! replacement is offered for them, and a "you may draw" is not asked of a player who can
//! draw nothing.

use vellum_card::prelude::{
    Ability, CardDef, Face, Governed, PlayerRules, Players, Purpose, Replacement, RuleChange,
    Types, When, card, draw, gain_life, may, you,
};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::bitboard::Bitboard;
use crate::facade::ids::{Seat, Slot};
use crate::facade::replacement::event::{self, Entry, Reason};
use crate::facade::state::{Count, Zone, ZoneKey};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Decklist, Profile};

/// "Each opponent can't draw more than one card each turn."
static LIMIT: CardDef = card(
    "Test Draw Limit",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(&RuleChange {
            players: Players::EachOpponent,
            what: Governed::Player(PlayerRules::ONE_DRAW_EACH_TURN),
            when: When::AsUsual,
        })])],
);

/// "If an opponent would draw a card, you gain 1 life instead."
static TOLL: CardDef = card(
    "Test Draw Toll",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[
            Ability::replacing(&Replacement::draws(Players::EachOpponent))
                .effect(&gain_life(you(), 1)),
        ])],
);

/// "Draw a card."
static DRAW_ONE: CardDef = card(
    "Test Draw One",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&draw(you(), 1))])],
);

/// "Draw three cards."
static DRAW_THREE: CardDef = card(
    "Test Draw Three",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&draw(you(), 3))])],
);

/// "You may draw a card."
static MAY_DRAW: CardDef = card(
    "Test May Draw",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&may(you(), &draw(you(), 1)))])],
);

static CARDS: CardTable =
    CardTable::new(&[&LAND, &LIMIT, &TOLL, &DRAW_ONE, &DRAW_THREE, &MAY_DRAW]);

const DECK: &Decklist = &[
    (30, "Test Land"),
    (1, "Test Draw Limit"),
    (1, "Test Draw Toll"),
    (4, "Test Draw One"),
    (4, "Test Draw Three"),
    (2, "Test May Draw"),
];

/// A game in the starting player's main phase, whose opponent controls Test Draw Limit, so
/// that the starting player can't draw more than one card each turn.
fn limited() -> (Game, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    assert!(
        g.t.can(Capability::CardsDrawn),
        "the rule counts cards drawn"
    );
    let limit = g.give(g.them, "Test Draw Limit", Zone::Battlefield);
    (g, limit)
}

/// Casts a `name` from `player`'s library and resolves it, returning the cards it put into
/// their hand.
fn cast_from_library(g: &mut Game, player: Seat, name: &str) -> Bitboard<Slot> {
    let spell = g.give(player, name, Zone::Hand);
    let hand = g.s.zone(ZoneKey::Of(player, Zone::Hand));
    g.pick(cast(spell));
    g.pass_both();
    assert!(g.s.stack().is_empty());
    g.s.zone(ZoneKey::Of(player, Zone::Hand)) & !hand
}

/// Moves the permanent in `slot` to its owner's graveyard.
fn leaves(g: &mut Game, slot: Slot) {
    event::move_batch(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        Bitboard::single(slot),
        Zone::Graveyard,
        Reason::Destroy,
        Entry::default(),
    )
    .unwrap();
}

#[test]
fn a_draw_of_three_draws_one_and_no_replacement_is_offered_for_the_others() {
    let (mut g, _) = limited();
    let (me, them) = (g.me, g.them);
    assert_eq!(cast_from_library(&mut g, me, "Test Draw Three").count(), 1);
    assert_eq!(g.s.counted(Count::CardsDrawn, me), 1);

    // A replacement of their draws would make its controller gain life, but the draws can't
    // happen, so it never applies (CR 614.17c).
    g.give(them, "Test Draw Toll", Zone::Battlefield);
    let library = g.s.library(me).len();
    assert!(cast_from_library(&mut g, me, "Test Draw Three").is_empty());
    assert_eq!(g.s.library(me).len(), library - 1, "only the spell left it");
    assert_eq!(g.s.player(them).life(), 20);
    assert_eq!(g.s.counted(Count::CardsDrawn, me), 1);
    assert_eq!(g.s.check_invariants(&g.t), Ok(()));
}

#[test]
fn a_card_drawn_before_the_rule_began_counts() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let (me, them) = (g.me, g.them);
    assert_eq!(cast_from_library(&mut g, me, "Test Draw One").count(), 1);
    g.give(them, "Test Draw Limit", Zone::Battlefield);
    assert!(cast_from_library(&mut g, me, "Test Draw One").is_empty());
    assert_eq!(g.s.counted(Count::CardsDrawn, me), 1);
}

#[test]
fn a_replaced_first_draw_leaves_the_count_at_zero_so_the_next_draw_happens() {
    let (mut g, _) = limited();
    let (me, them) = (g.me, g.them);
    let toll = g.give(them, "Test Draw Toll", Zone::Battlefield);

    // The first draw may happen, and is replaced: it never happened (CR 614.6).
    assert!(cast_from_library(&mut g, me, "Test Draw One").is_empty());
    assert_eq!(g.s.player(them).life(), 21);
    assert_eq!(g.s.counted(Count::CardsDrawn, me), 0);

    // With the replacement gone, one of three draws happens.
    leaves(&mut g, toll);
    assert_eq!(cast_from_library(&mut g, me, "Test Draw Three").count(), 1);
    assert_eq!(g.s.counted(Count::CardsDrawn, me), 1);
}

#[test]
fn a_you_may_draw_is_not_offered_to_a_player_who_can_draw_nothing() {
    let (mut g, _) = limited();
    let me = g.me;

    // Before they draw, the question is asked.
    let spell = g.give(me, "Test May Draw", Zone::Hand);
    g.pick(cast(spell));
    g.pass_both();
    assert_eq!(g.current().prompt.purpose, Purpose::MayDraw);
    g.choose(crate::facade::Choice(0));
    assert!(g.s.stack().is_empty());
    assert_eq!(g.s.counted(Count::CardsDrawn, me), 1);

    // Once they have drawn a card, it resolves without asking.
    let spell = g.give(me, "Test May Draw", Zone::Hand);
    g.pick(cast(spell));
    g.pass_both();
    assert!(g.s.stack().is_empty());
    assert_ne!(g.current().prompt.purpose, Purpose::MayDraw);
    assert_eq!(g.s.counted(Count::CardsDrawn, me), 1);
}

#[test]
fn the_rule_ends_when_its_permanent_leaves() {
    let (mut g, limit) = limited();
    let me = g.me;
    assert_eq!(cast_from_library(&mut g, me, "Test Draw One").count(), 1);
    leaves(&mut g, limit);
    assert_eq!(cast_from_library(&mut g, me, "Test Draw Three").count(), 3);
    assert_eq!(g.s.counted(Count::CardsDrawn, me), 4);
}
