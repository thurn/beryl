//! The command zone: where each commander starts, casting it from there, and the commander
//! tax.

use crate::facade::card::{CardDef, Castings, Face, FaceIx, ManaCost, Supertypes, Types};
use crate::facade::filter::{Evaluate as _, Filter};
use crate::facade::ids::{LargeCardIx, Seat};
use crate::facade::replacement::event::Sink;
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::zone::Place;
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Large, Observation, Opt,
    Profile, Replay, Scratch, State, Step, TurnStep, apply, next,
};
use crate::{LAND, SPELL_A};
use vellum_card::Words;
use vellum_kernel::format::Format;

/// A legendary creature costing {1}{W}, which the test lands pay for.
static COMMANDER: CardDef = vellum_card::card(
    "Test Taxed Commander",
    &[Face {
        supertypes: Supertypes::LEGENDARY,
        types: Types::CREATURE,
        cost: ManaCost::new(1, [1, 0, 0, 0, 0, 0]),
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &SPELL_A, &COMMANDER]);

/// A 99-card library: half lands, half spells nothing can pay for.
const LIBRARY: &Decklist = &[(50, "Test Land"), (49, "Test Spell A")];
const LEADER: &Decklist = &[(1, "Test Taxed Commander")];

/// A Commander game of `seats` seats, dealt in Large, with every player having kept their
/// opening hand and the starting player holding priority in their first main phase.
fn commander_game(seats: usize) -> (GameTable, State<Large>) {
    let t = GameTable::with_commanders(
        Format::COMMANDER,
        &CARDS,
        &vec![LIBRARY; seats],
        &vec![LEADER; seats],
    )
    .unwrap();
    let mut s = State::<Large>::deal(&t, 7, Profile::EXACT).unwrap();
    loop {
        let d = decide(&t, &mut s);
        if d.kind == DecisionKind::Priority {
            break;
        }
        // Play first, and keep.
        apply(&mut s, &t, &mut Scratch::new(), &mut Replay, Choice(0));
    }
    (t, s)
}

fn decide(t: &GameTable, s: &mut State<Large>) -> Decision<Large> {
    match next(s, t, &mut Scratch::new(), &mut Replay) {
        Step::Decide(d) => d,
        Step::Over(o) => panic!("the game ended: {o:?}"),
    }
}

/// `player`'s commander.
fn commander(s: &State<Large>, player: Seat) -> <Large as crate::facade::Layout>::Slot {
    let commanders: Vec<_> = crate::fixture_slots(s.commanders_of(player)).collect();
    assert_eq!(commanders.len(), 1);
    commanders[0]
}

/// The seat that casts: the first. A seat past the second can't yet record a mana
/// ability's controller (`AbilityController` keeps one bit), so no test casts from one.
fn caster() -> Seat {
    Seat::P0
}

/// Makes it `player`'s precombat main phase with an empty stack and priority.
fn main_phase(s: &mut State<Large>, player: Seat) {
    let mut board = s.board();
    board.set_active(player);
    board.set_step(TurnStep::PrecombatMain);
    board.set_priority(player);
}

/// Puts `n` lands from `player`'s library onto the battlefield, ready to tap.
fn give_lands(t: &GameTable, s: &mut State<Large>, player: Seat, n: usize) {
    for _ in 0..n {
        let land = *s
            .library(player)
            .iter()
            .find(|&&slot| s.definition_name(t, slot) == LAND.name)
            .expect("a land left in the library");
        s.move_object(&mut Sink::off(), land, Zone::Battlefield, Place::Top)
            .unwrap();
        s.board().set_sick(land, false);
    }
}

/// `player`'s lands, and how many of them are tapped.
fn tapped_lands(t: &GameTable, s: &State<Large>, player: Seat) -> usize {
    crate::fixture_slots(s.zone(ZoneKey::Of(player, Zone::Battlefield)))
        .filter(|&slot| s.definition_name(t, slot) == LAND.name && s.object(slot).is_tapped())
        .count()
}

/// Untaps every one of `player`'s lands.
fn untap_lands(s: &mut State<Large>, player: Seat) {
    for slot in crate::fixture_slots(s.zone(ZoneKey::Of(player, Zone::Battlefield))) {
        s.board().set_tapped(slot, false);
    }
}

fn cast(slot: <Large as crate::facade::Layout>::Slot) -> Opt<Large> {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    }
}

/// Whether the open priority decision offers casting the card in `slot`.
fn offers(
    t: &GameTable,
    s: &mut State<Large>,
    slot: <Large as crate::facade::Layout>::Slot,
) -> bool {
    let d = decide(t, s);
    d.kind == DecisionKind::Priority
        && (0..d.len()).any(|i| d.candidates.option(Choice(i as u16)) == Some(cast(slot)))
}

/// `player` casts their commander from the command zone, answering every question of the cast
/// with its first answer, and the spell resolves. Returns how many lands paid for it.
fn cast_commander(t: &GameTable, s: &mut State<Large>, player: Seat) -> usize {
    let slot = commander(s, player);
    let before = tapped_lands(t, s, player);
    let d = decide(t, s);
    let c = (0..d.len())
        .map(|i| Choice(i as u16))
        .find(|&c| d.candidates.option(c) == Some(cast(slot)))
        .unwrap_or_else(|| panic!("the commander's cast is not offered in {d:?}"));
    apply(s, t, &mut Scratch::new(), &mut Replay, c);
    // Answer the cast's questions, then pass until the spell has resolved.
    while s.object(slot).zone() != Zone::Battlefield {
        decide(t, s);
        apply(s, t, &mut Scratch::new(), &mut Replay, Choice(0));
    }
    tapped_lands(t, s, player) - before
}

/// Puts `player`'s commander back into the command zone, as its owner may choose when it would
/// leave the battlefield, and untaps their lands.
fn return_commander(t: &GameTable, s: &mut State<Large>, player: Seat) {
    let slot = commander(s, player);
    s.move_object(&mut Sink::off(), slot, Zone::Command, Place::Top)
        .unwrap();
    untap_lands(s, player);
    main_phase(s, player);
    let _ = t;
}

/// The deal puts each seat's commander face up into the command zone, and the other 99 cards
/// of their deck into their library (CR 903.6).
fn deals_commanders_into_the_command_zone(seats: usize) {
    let (t, s) = commander_game(seats);
    let card = t.index_named::<LargeCardIx>(COMMANDER.name).unwrap();
    assert_eq!(s.command_zone().count() as usize, seats);
    assert_eq!(s.in_zone(Zone::Command), s.command_zone());
    for seat in s.seated().in_seat_order() {
        let slot = commander(&s, seat);
        assert_eq!(s.object(slot).zone(), Zone::Command);
        assert_eq!(s.object(slot).owner(), Some(seat));
        assert_eq!(s.card_really_is(slot), card);
        assert!(s.in_command_zone(slot));
        assert!(s.is_commander(slot));
        assert_eq!(s.casts(slot), 0);
        assert!(!s.library(seat).contains(&slot));
        let hand = s.zone(ZoneKey::Of(seat, Zone::Hand)).count() as usize;
        assert_eq!(s.library(seat).len() + hand, 99);
        // Face up in a public zone, every player knows it.
        for viewer in s.seated().in_seat_order() {
            let o = Observation::new(&s, viewer);
            assert_eq!(o.card(slot), Some(card));
            assert!(o.command_zone().contains(slot));
            assert!(o.is_commander(slot));
        }
    }
    s.check_invariants(&t).unwrap();
}

#[test]
fn the_deal_puts_each_commander_in_the_command_zone() {
    for seats in [2, 4, 6] {
        deals_commanders_into_the_command_zone(seats);
    }
}

/// Each cast from the command zone costs {2} more than the one before (CR 903.8): {1}{W}, then
/// {3}{W}, then {5}{W}.
fn the_tax_rises_by_two_each_cast(seats: usize) {
    let (t, mut s) = commander_game(seats);
    let me = caster();
    let slot = commander(&s, me);
    main_phase(&mut s, me);
    give_lands(&t, &mut s, me, 1);
    assert!(!offers(&t, &mut s, slot), "one land pays for no {{1}}{{W}}");
    give_lands(&t, &mut s, me, 1);
    assert_eq!(cast_commander(&t, &mut s, me), 2);
    assert_eq!(s.casts(slot), 1);
    assert!(
        s.is_commander(slot),
        "a commander stays one on the battlefield"
    );

    for (cost, lands) in [(4, 2), (6, 2)] {
        return_commander(&t, &mut s, me);
        assert!(s.in_command_zone(slot));
        give_lands(&t, &mut s, me, lands - 1);
        assert!(
            !offers(&t, &mut s, slot),
            "{} lands pay for no cost of {cost}",
            cost - 1
        );
        give_lands(&t, &mut s, me, 1);
        assert_eq!(cast_commander(&t, &mut s, me), cost);
    }
    assert_eq!(s.casts(slot), 3);
    s.check_invariants(&t).unwrap();
}

#[test]
fn casting_a_commander_costs_two_more_for_each_earlier_cast() {
    for seats in [2, 4] {
        the_tax_rises_by_two_each_cast(seats);
    }
}

/// A player pays tax only for their own casts of their own commander, and can't cast another
/// player's commander.
fn each_player_pays_tax_on_their_own_casts(seats: usize) {
    let (t, mut s) = commander_game(seats);
    let me = caster();
    let them = s.next_player(me);
    let (mine, theirs) = (commander(&s, me), commander(&s, them));
    main_phase(&mut s, me);
    give_lands(&t, &mut s, me, 2);
    assert!(
        !offers(&t, &mut s, theirs),
        "only its owner casts a commander"
    );
    assert_eq!(cast_commander(&t, &mut s, me), 2);
    return_commander(&t, &mut s, me);

    main_phase(&mut s, them);
    give_lands(&t, &mut s, them, 2);
    assert!(
        !offers(&t, &mut s, mine),
        "only its owner casts a commander"
    );
    assert_eq!(cast_commander(&t, &mut s, them), 2);
    assert_eq!((s.casts(mine), s.casts(theirs)), (1, 1));
    s.check_invariants(&t).unwrap();
}

#[test]
fn each_player_pays_tax_only_on_their_own_casts() {
    for seats in [2, 4] {
        each_player_pays_tax_on_their_own_casts(seats);
    }
}

/// A copy of a commander is a new object, not the card designated as a commander (CR 903.3).
fn a_copy_is_not_a_commander(seats: usize) {
    let (t, mut s) = commander_game(seats);
    let me = caster();
    let slot = commander(&s, me);
    main_phase(&mut s, me);
    give_lands(&t, &mut s, me, 2);
    cast_commander(&t, &mut s, me);
    let copy = s.make_card_copy(&t, &mut Sink::off(), slot, me).unwrap();
    assert_eq!(s.object(copy).zone(), Zone::Battlefield);
    assert!(s.is_commander(slot));
    assert!(!s.is_commander(copy));
    assert!(Filter::Commander.matches(&s, &t, slot, me, &Words::NONE));
    assert!(!Filter::Commander.matches(&s, &t, copy, me, &Words::NONE));
    assert_eq!(
        crate::fixture_slots(s.commanders_of(me)).collect::<Vec<_>>(),
        [slot]
    );
}

#[test]
fn a_copy_of_a_commander_is_not_a_commander() {
    for seats in [2, 4] {
        a_copy_is_not_a_commander(seats);
    }
}
