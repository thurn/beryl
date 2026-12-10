//! Games of more than two seats in [`Large`]: the deal, turn order and who is still in the game.

use vellum_card::definition::Shape;
use vellum_card::{AbilityIx, CardDef, Face, FaceIx, Types, Zone};

use crate::bitboard::Bitboard;
use crate::fit::Misfit;
use crate::format::Format;
use crate::ids::{LargeCardIx, LargeSlot, Seat, Slot, SlotId, SlotPlace};
use crate::layout::{Large, Small};
use crate::player_set::PlayerSet;
use crate::profile::Profile;
use crate::state::{AbilityController, AbilityRef, State, TriggerInfo, TriggeredAbility};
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
    let t =
        GameTable::with_commanders(Format::COMMANDER, &CARDS, &decks, &[leader; 4], &[]).unwrap();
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
        GameTable::with_commanders(format, &CARDS, &decks, commanders, &[]).err()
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

/// A delayed ability of the card in `seat`'s library, controlled by `seat`.
fn delayed_of<L: crate::layout::Layout>(
    s: &State<L>,
    seat: Seat,
) -> AbilityRef<L, TriggeredAbility> {
    let slot = s.library(seat)[0];
    AbilityRef {
        source: Some(s.object_ref(slot)),
        card: L::Card::default(),
        face: FaceIx::default(),
        ability: TriggeredAbility::own(AbilityIx::new(0)),
        controller: seat.into(),
    }
}

#[test]
fn stack_records_name_every_seat_of_a_large_game() {
    let (_, mut s) = dealt(4);
    // An ability controlled by the fourth seat keeps its controller beside the records
    // that share its bits.
    let controller = AbilityController::<Large>::from(Seat::P3);
    assert_eq!(controller.seat(), Seat::P3);
    let paid = vellum_card::CastingKinds::from_packed(1);
    assert_eq!(controller.with_cast_costs(paid).seat(), Seat::P3);
    assert_eq!(controller.with_cast_costs(paid).cast_costs(), Some(paid));
    for seat in Seat::ALL {
        assert_eq!(AbilityController::<Large>::from(seat).seat(), seat);
    }

    // A trigger about the third seat names that player, not a carried group.
    let info = TriggerInfo::<Large>::new(None, Seat::P2, 3);
    assert_eq!(info.player(), Seat::P2);
    assert!(!info.carries_group());
    let replicated = info.with_replicate_paid();
    assert!(replicated.replicate_paid() && !replicated.carries_group());
    assert_eq!(replicated.player(), Seat::P2);
    let names_entry = info.with_stack_entry(1);
    assert_eq!(names_entry.player(), Seat::P2);
    assert!(names_entry.stack_entry().is_some() && !names_entry.carries_group());

    // A delayed ability of the fourth seat carrying two of its cards.
    let of = delayed_of(&s, Seat::P3);
    let cards: Bitboard<LargeSlot> = s.library(Seat::P3)[..2].iter().copied().collect();
    s.delay_trigger(of, 0, cards, None).unwrap();
    let delayed = s.delayed()[0];
    assert_eq!(delayed.of.controller.seat(), Seat::P3);
    assert!(delayed.info.carries_group());
    assert_eq!(s.carried_group(delayed.info), cards);
}

#[test]
fn a_carried_group_widened_from_small_keeps_its_objects() {
    let t = table(2);
    let mut s = State::<Small>::deal(&t, 3, Profile::EXACT).unwrap();
    let of = delayed_of(&s, Seat::P1);
    let cards: Bitboard<Slot> = s.library(Seat::P1)[..3].iter().copied().collect();
    s.delay_trigger(of, 0, cards, None).unwrap();
    let small = s.delayed()[0];
    assert!(small.info.carries_group());

    let wide = s.widen();
    let large = wide.delayed()[0];
    assert!(large.info.carries_group());
    assert_eq!(large.of.controller.seat(), Seat::P1);
    let widened: Bitboard<LargeSlot> = cards.iter().map(|slot| slot.to().unwrap()).collect();
    assert_eq!(wide.carried_group(large.info), widened);
    // And back: the same group, at the same handle.
    let back = wide.try_relayout::<Small>(&t).unwrap();
    assert_eq!(back, s);
    assert_eq!(back.delayed()[0], small);
}
