//! Which cards were drawn this turn (`Memo::Drawn`, read by `Objects::DrawnThisTurn`), and a
//! trigger on a player's `n`th card drawn in a turn (`Draws::Nth`).

use vellum_card::prelude::{
    Ability, Amount, CardDef, Effect, Face, Objects, Players, Replacement, Trigger, TurnStep,
    Types, card, draw, each_opponent, gain_life, you,
};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::bitboard::Bitboard;
use crate::facade::ids::{Seat, Slot};
use crate::facade::replacement::event::{self, Entry, Reason};
use crate::facade::state::{Count, Zone, ZoneKey};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Profile};

/// "Each opponent loses 1 life for each card in your hand drawn this turn."
static READER: CardDef = card(
    "Test Drawn Reader",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&Effect::LoseLife {
            player: each_opponent(),
            amount: Amount::Count(&Objects::DrawnThisTurn(&Players::You)),
        })])],
);

/// "At the beginning of your upkeep, draw a card."
static UPKEEP_DRAW: CardDef = card(
    "Test Upkeep Draw",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[
            Ability::triggered(&Trigger::step(TurnStep::Upkeep, Players::You))
                .effect(&draw(you(), 1)),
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

/// "Draw four cards."
static DRAW_FOUR: CardDef = card(
    "Test Draw Four",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&draw(you(), 4))])],
);

/// "Whenever you draw your third card each turn, you gain 5 life."
static THIRD_DRAW: CardDef = card(
    "Test Third Draw",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[
            Ability::triggered(&Trigger::draws_nth(Players::You, 3)).effect(&gain_life(you(), 5))
        ])],
);

/// "If you would draw a card, you gain 1 life instead."
static DRAW_WARD: CardDef = card(
    "Test Draw Ward",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[
            Ability::replacing(&Replacement::draws(Players::You)).effect(&gain_life(you(), 1))
        ])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &READER,
    &UPKEEP_DRAW,
    &DRAW_ONE,
    &DRAW_FOUR,
    &THIRD_DRAW,
    &DRAW_WARD,
]);

/// A deck with a card that reads which cards were drawn this turn.
const READING: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Drawn Reader"),
    (2, "Test Upkeep Draw"),
    (4, "Test Draw One"),
];

/// A deck with a trigger on the third card drawn, and nothing that reads which cards they were.
const COUNTING: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Third Draw"),
    (2, "Test Draw Ward"),
    (6, "Test Draw One"),
    (2, "Test Draw Four"),
];

/// Casts the spell in `slot` and passes until the stack is empty, its triggers resolved too.
fn resolve(g: &mut Game, slot: Slot) {
    g.pick(cast(slot));
    // A trigger goes on the stack as the next decision is asked.
    while {
        g.current();
        !g.s.stack().is_empty()
    } {
        g.pass_both();
    }
}

/// Casts a `name` from `player`'s library, returning the cards it put into their hand.
fn cast_from_library(g: &mut Game, player: Seat, name: &str) -> Bitboard<Slot> {
    let spell = g.give(player, name, Zone::Hand);
    let hand = g.s.zone(ZoneKey::Of(player, Zone::Hand));
    resolve(g, spell);
    g.s.zone(ZoneKey::Of(player, Zone::Hand)) & !hand
}

/// Passes priority until it is `active`'s precombat main phase of the next turn.
fn next_main(g: &mut Game, active: Seat) {
    let turn = g.s.turn().number();
    while g.s.turn().number() == turn || g.s.turn().step() != TurnStep::PrecombatMain {
        assert_eq!(g.decide().kind, DecisionKind::Priority);
        g.choose(Choice(0));
    }
    assert_eq!(g.s.turn().active(), active);
}

#[test]
fn cards_drawn_in_the_upkeep_and_the_draw_step_are_drawn_this_turn_until_cleanup() {
    let mut g = Game::with(&CARDS, READING, Profile::EXACT);
    let (me, them) = (g.me, g.them);
    assert!(g.t.can(Capability::DrawnMemo));
    g.give(them, "Test Upkeep Draw", Zone::Battlefield);
    let before = g.s.zone(ZoneKey::Of(them, Zone::Hand));

    // Their upkeep trigger draws a card, and their draw step another.
    next_main(&mut g, them);
    let drawn = g.s.zone(ZoneKey::Of(them, Zone::Hand)) & !before;
    assert_eq!(drawn.count(), 2);
    assert_eq!(g.s.drawn_this_turn(them), drawn);
    assert!(g.s.drawn_this_turn(me).is_empty());

    // A card put into the hand without drawing it was not drawn, and the reader counts the two.
    let reader = g.give(them, "Test Drawn Reader", Zone::Hand);
    assert_eq!(g.s.drawn_this_turn(them), drawn);
    resolve(&mut g, reader);
    assert_eq!(g.s.player(me).life(), 18);
    assert_eq!(g.s.check_invariants(&g.t), Ok(()));

    // Cleanup ends every memo of a card drawn, and the cards stay in the hand.
    next_main(&mut g, me);
    assert!(g.s.drawn_this_turn(them).is_empty());
    assert_eq!(g.s.zone(ZoneKey::Of(them, Zone::Hand)) & drawn, drawn);
    assert!(drawn.all(|slot| g.s.memos(slot).iter().next().is_none()));
}

#[test]
fn a_drawn_card_that_leaves_the_hand_and_returns_was_not_drawn_this_turn() {
    let mut g = Game::with(&CARDS, READING, Profile::EXACT);
    let me = g.me;
    let drawn = cast_from_library(&mut g, me, "Test Draw One");
    assert_eq!(drawn.count(), 1);
    assert_eq!(g.s.drawn_this_turn(me), drawn);

    // A new object returns (CR 400.7), which was never drawn.
    for zone in [Zone::Graveyard, Zone::Hand] {
        event::move_batch(
            &mut g.s,
            &g.t,
            &mut g.x.events,
            drawn,
            zone,
            Reason::Return,
            Entry::default(),
        )
        .unwrap();
    }
    assert_eq!(g.s.zone(ZoneKey::Of(me, Zone::Hand)) & drawn, drawn);
    assert!(g.s.drawn_this_turn(me).is_empty());
    assert_eq!(g.s.check_invariants(&g.t), Ok(()));
}

#[test]
fn a_draw_of_four_triggers_on_the_third_card_once() {
    let mut g = Game::with(&CARDS, COUNTING, Profile::EXACT);
    let me = g.me;
    assert!(g.t.can(Capability::CardsDrawn));
    g.give(me, "Test Third Draw", Zone::Battlefield);

    assert_eq!(cast_from_library(&mut g, me, "Test Draw Four").count(), 4);
    assert_eq!(g.s.counted(Count::CardsDrawn, me), 4);
    assert_eq!(g.s.player(me).life(), 25);

    // The fifth card is not the third.
    cast_from_library(&mut g, me, "Test Draw One");
    assert_eq!(g.s.player(me).life(), 25);
}

#[test]
fn a_replaced_draw_is_not_counted_toward_the_third_card() {
    let mut g = Game::with(&CARDS, COUNTING, Profile::EXACT);
    let me = g.me;
    g.give(me, "Test Third Draw", Zone::Battlefield);
    let ward = g.give(me, "Test Draw Ward", Zone::Battlefield);

    // Each of the four draws is replaced (CR 614.6): none happened.
    assert!(cast_from_library(&mut g, me, "Test Draw Four").is_empty());
    assert_eq!(g.s.counted(Count::CardsDrawn, me), 0);
    assert_eq!(g.s.player(me).life(), 24);

    event::move_batch(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        Bitboard::single(ward),
        Zone::Graveyard,
        Reason::Destroy,
        Entry::default(),
    )
    .unwrap();
    // The first and second cards drawn trigger nothing, and the third does.
    cast_from_library(&mut g, me, "Test Draw One");
    cast_from_library(&mut g, me, "Test Draw One");
    assert_eq!(g.s.player(me).life(), 24);
    cast_from_library(&mut g, me, "Test Draw One");
    assert_eq!(g.s.counted(Count::CardsDrawn, me), 3);
    assert_eq!(g.s.player(me).life(), 29);
}

#[test]
fn a_game_with_no_card_that_reads_drawn_cards_writes_no_memo() {
    let mut g = Game::with(&CARDS, COUNTING, Profile::EXACT);
    let me = g.me;
    assert!(!g.t.can(Capability::DrawnMemo));
    let drawn = cast_from_library(&mut g, me, "Test Draw Four");
    assert_eq!(drawn.count(), 4);
    assert!(g.s.drawn_this_turn(me).is_empty());
    assert!(drawn.all(|slot| g.s.memos(slot).iter().next().is_none()));
}
