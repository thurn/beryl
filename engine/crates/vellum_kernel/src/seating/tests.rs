//! Games of more than two seats in [`Large`]: the deal, turn order and who is still in the game.

use vellum_card::definition::Shape;
use vellum_card::{CardDef, Face, Types, Zone};

use crate::fit::Misfit;
use crate::format::Format;
use crate::ids::{LargeCardIx, LargeSlot, Seat, SlotId, SlotPlace};
use crate::layout::{Large, Small};
use crate::player_set::PlayerSet;
use crate::profile::Profile;
use crate::state::State;
use crate::table::{CardTable, Decklist, GameTable, TableError};

static BEAR: CardDef = CardDef {
    name: "Test Bear",
    shape: Shape::Single,
    faces: &[Face {
        name: "Test Bear",
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        ..Face::EMPTY
    }],
    tokens: &[],
};
static CARDS: CardTable = CardTable::new(&[&BEAR]);
const DECK: &Decklist = &[(60, "Test Bear")];

/// A constructed table of `seats` seats, each playing a deck of 60 bears.
fn table(seats: usize) -> GameTable {
    GameTable::for_seats(Format::CONSTRUCTED, &CARDS, &vec![DECK; seats], &[]).unwrap()
}

/// A game of `seats` seats dealt in Large.
fn dealt(seats: usize) -> (GameTable, State<Large>) {
    let t = table(seats);
    let s = State::<Large>::deal(&t, 3, Profile::EXACT).unwrap();
    (t, s)
}

#[test]
fn four_seats_are_dealt_in_large_each_library_in_its_own_slots() {
    let (t, s) = dealt(4);
    assert_eq!(t.seats(), 4);
    assert_eq!(s.players(), PlayerSet::seats(4));
    assert_eq!(s.seated(), PlayerSet::seats(4));
    for seat in s.players().in_seat_order() {
        let library = s.library(seat);
        assert_eq!(library.len(), 60);
        for (i, &slot) in library.iter().enumerate() {
            let SlotPlace::Deck(owner, place) = slot.place() else {
                panic!("a library card in the pool");
            };
            assert_eq!(owner, seat, "card {i} of seat {seat}'s library");
            assert!(place < 60);
            assert_eq!(s.object(slot).owner(), Some(seat));
            assert_eq!(s.object(slot).zone, Zone::Library);
        }
        assert_eq!(s.player(seat).life(), 20);
    }
    s.check_invariants(&t).unwrap();
}

#[test]
fn a_game_of_more_than_two_does_not_fit_small() {
    let t = table(4);
    assert_eq!(
        State::<Small>::deal(&t, 3, Profile::EXACT),
        Err(Misfit::TooManySeats { seats: 4, room: 2 })
    );
    let (t, s) = dealt(4);
    assert_eq!(
        s.try_relayout::<Small>(&t).err(),
        Some(Misfit::TooManySeats { seats: 4, room: 2 })
    );
    // A game of two dealt in Large is the game of two widened from Small.
    let two = table(2);
    let small = State::<Small>::deal(&two, 3, Profile::EXACT).unwrap();
    let large = State::<Large>::deal(&two, 3, Profile::EXACT).unwrap();
    assert_eq!(small.widen().first_difference(&large), None);
    assert_eq!(large.try_relayout::<Small>(&two).unwrap(), small);
}

#[test]
fn six_seats_are_dealt_and_wrap_around() {
    let (t, s) = dealt(Seat::MAX);
    assert_eq!(s.players(), PlayerSet::EVERYONE);
    assert_eq!(s.library(Seat::P5).len(), 60);
    assert!(
        s.library(Seat::P5)
            .iter()
            .all(|slot| matches!(slot.place(), SlotPlace::Deck(Seat::P5, _)))
    );
    assert_eq!(s.next_player(Seat::P5), Seat::P0);
    s.check_invariants(&t).unwrap();
    assert_eq!(LargeSlot::POOL, Seat::MAX * LargeSlot::DECK_SLOTS);
}

#[test]
fn turn_order_wraps_and_skips_a_player_who_has_left() {
    let (t, mut s) = dealt(4);
    assert_eq!(s.next_player(Seat::P0), Seat::P1);
    assert_eq!(s.next_player(Seat::P3), Seat::P0);

    s.mark_left(Seat::P1);
    assert_eq!(s.players(), PlayerSet::of([Seat::P0, Seat::P2, Seat::P3]));
    assert_eq!(s.seated(), PlayerSet::seats(4));
    assert_eq!(
        s.opponents_of(Seat::P0),
        PlayerSet::of([Seat::P2, Seat::P3])
    );
    assert_eq!(s.next_player(Seat::P0), Seat::P2);
    // Defined for the player who left too: who comes after their seat.
    assert_eq!(s.next_player(Seat::P1), Seat::P2);
    assert_eq!(s.next_player(Seat::P3), Seat::P0);
    let order: Vec<Seat> = s
        .players_in_turn_order_from(Seat::P3, s.players())
        .collect();
    assert_eq!(order, [Seat::P3, Seat::P0, Seat::P2]);

    // Priority goes around the players still in the game before all have passed.
    s.board()
        .begin_at(1, Seat::P0, vellum_card::TurnStep::PrecombatMain);
    assert!(!s.pass_priority());
    assert_eq!(s.turn().priority(), Seat::P2);
    assert!(!s.pass_priority());
    assert_eq!(s.turn().priority(), Seat::P3);
    assert!(s.pass_priority());

    // The seating is part of the position, and goes with the game to another layout.
    let mut again = State::<Large>::deal(&t, 3, Profile::EXACT).unwrap();
    again
        .board()
        .begin_at(1, Seat::P0, vellum_card::TurnStep::PrecombatMain);
    assert_ne!(s.canonical_hash(), again.canonical_hash());
    let relaid: State<Large> = s.try_relayout(&t).unwrap();
    assert_eq!(relaid.players(), s.players());
}

#[test]
fn a_game_of_two_seats_both_players_for_good() {
    let t = table(2);
    let s = State::<Small>::deal(&t, 3, Profile::EXACT).unwrap();
    assert_eq!(s.players(), PlayerSet::seats(2));
    assert_eq!(s.seated(), s.players());
    assert_eq!(s.next_player(Seat::P1), Seat::P0);
}

#[test]
fn a_table_seats_as_many_as_its_format_allows() {
    let decks = [DECK; Seat::MAX + 1];
    let refused =
        |format, seats: usize| GameTable::for_seats(format, &CARDS, &decks[..seats], &[]).err();
    assert_eq!(
        refused(Format::CONSTRUCTED, Seat::MAX + 1),
        Some(TableError::Seats { count: 7 })
    );
    assert_eq!(
        refused(Format::CONSTRUCTED, 1),
        Some(TableError::Seats { count: 1 })
    );
    assert_eq!(
        refused(Format::SHARED_DECK, 3),
        Some(TableError::Seats { count: 3 })
    );
    assert_eq!(refused(Format::CONSTRUCTED, 3), None);
}

#[test]
fn a_commander_table_holds_one_commander_per_seat_apart_from_its_library() {
    let leader: &Decklist = &[(1, "Test Bear")];
    let decks = [DECK; 4];
    let t = GameTable::with_commanders(Format::COMMANDER, &CARDS, &decks, &[leader; 4]).unwrap();
    for seat in Seat::ALL.into_iter().take(4) {
        assert_eq!(t.commander::<LargeCardIx>(seat).len(), 1);
        assert_eq!(t.deck_len(seat), 60);
    }
    assert_eq!(t.commander::<LargeCardIx>(Seat::P4).len(), 0);
    let s = State::<Large>::deal(&t, 3, Profile::EXACT).unwrap();
    for seat in s.players().in_seat_order() {
        assert_eq!(s.library(seat).len(), 60);
        assert_eq!(s.player(seat).life(), 40);
    }

    let refused = |format, commanders: &[&Decklist]| {
        GameTable::with_commanders(format, &CARDS, &decks, commanders).err()
    };
    // A seat without its commander, a seat with two, and a commander in a format without them.
    assert_eq!(
        refused(Format::COMMANDER, &[leader; 3]),
        Some(TableError::Commander {
            player: Seat::P3,
            count: 0
        })
    );
    let two: &Decklist = &[(2, "Test Bear")];
    assert_eq!(
        refused(Format::COMMANDER, &[leader, two]),
        Some(TableError::Commander {
            player: Seat::P1,
            count: 2
        })
    );
    assert_eq!(
        refused(Format::CONSTRUCTED, &[leader]),
        Some(TableError::Commander {
            player: Seat::P0,
            count: 1
        })
    );
    assert_eq!(
        refused(Format::COMMANDER, &[leader; 5]),
        Some(TableError::Seats { count: 4 })
    );
}
