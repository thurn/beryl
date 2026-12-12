//! Tests for 64-bit [`Large`] numeric quantities, lifted `Layout::Count`/`Layout::Mana` fields,
//! and `Large -> Small` [`State::try_relayout`] range rejection.

use vellum_card::definition::Shape;
use vellum_card::{
    CardDef, Castings, CounterKind, Face, FaceIx, ManaColor, ManaCost, Prompt, Purpose, Types, Zone,
};

use super::{Large, LifeNumber, Number, SignedNumber, Small, UnsignedNumber};
use crate::decision::{Decision, DecisionKind, Opt};
use crate::event::{Event, Sink};
use crate::fit::Misfit;
use crate::format::Format;
use crate::ids::{CardId, LargeCardIx, LargeSlot, Seat, SlotId};
use crate::memos::Memo;
use crate::pending::{Pending, Resolving};
use crate::profile::Profile;
use crate::query::spell_mana_value;
use crate::stack::{StackEntry, StackItem};
use crate::state::State;
use crate::table::{CardTable, GameTable};

static ONE_CARD: CardTable = CardTable::new(&[&CardDef {
    name: "Test X Spell",
    shape: Shape::Single,
    faces: &[Face {
        name: "Test X Spell",
        cost: ManaCost::X,
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
}]);

fn dealt_large() -> (GameTable, State<Large>) {
    let deck: &[(u8, &str)] = &[(60, "Test X Spell")];
    let t = GameTable::new(Format::CONSTRUCTED, &ONE_CARD, [deck, deck]).unwrap();
    let s = State::<Small>::new(&t, 7, Profile::EXACT).unwrap();
    (t, s.widen())
}

#[test]
fn large_life_exceeds_32_bit_and_rejects_small_relayout() {
    let (t, mut large) = dealt_large();
    let big: i64 = i64::from(i32::MAX) + 1_000_000;
    large.gain_life(Seat::P0, big).unwrap();
    assert_eq!(large.player(Seat::P0).life(), 20 + big);
    assert!(matches!(
        large.try_relayout::<Small>(&t),
        Err(Misfit::ValueOutOfRange {
            quantity: "life total",
            ..
        })
    ));

    // Negative life below i32::MIN also holds in Large and is rejected by Small.
    let (t2, mut neg) = dealt_large();
    neg.lose_life(Seat::P0, big).unwrap();
    neg.lose_life(Seat::P0, big).unwrap();
    assert!(neg.player(Seat::P0).life() < i64::from(i32::MIN));
    assert!(matches!(
        neg.try_relayout::<Small>(&t2),
        Err(Misfit::ValueOutOfRange {
            quantity: "life total",
            ..
        })
    ));
}

#[test]
fn large_pt_and_counters_exceed_32_bit_and_reject_small_relayout() {
    let (t, mut large) = dealt_large();
    let slot = LargeSlot::from_index(0);
    large.board().place(slot, Zone::Battlefield).unwrap();

    let big_pt: i64 = i64::from(i32::MAX) + 42_000;
    large.derived[0].power = big_pt;
    large.flags.derived_dirty = false;
    let power = large.derived(slot).power;
    assert_eq!(power, big_pt);
    assert!(matches!(
        large.try_relayout::<Small>(&t),
        Err(Misfit::ValueOutOfRange {
            quantity: "power",
            ..
        })
    ));

    // Reset power to fit Small, then exceed 32-bit toughness.
    large.derived[0].power = 1;
    large.derived[0].toughness = big_pt;
    assert!(matches!(
        large.try_relayout::<Small>(&t),
        Err(Misfit::ValueOutOfRange {
            quantity: "toughness",
            ..
        })
    ));

    // Reset toughness, then add >u32::MAX +1/+1 counters.
    large.derived[0].toughness = 1;
    let big_count: u64 = u64::from(u32::MAX) + 500;
    let current = large.current(large.object_ref(slot)).unwrap();
    large
        .add_counters(current, CounterKind::PlusOne, big_count, false)
        .unwrap();
    assert_eq!(large.counters_of(slot, CounterKind::PlusOne), big_count);
    assert!(matches!(
        large.try_relayout::<Small>(&t),
        Err(Misfit::ValueOutOfRange { .. })
    ));
}

#[test]
fn large_mana_exceeds_32_bit_and_rejects_small_relayout() {
    let (t, mut large) = dealt_large();
    let big_mana: u64 = u64::from(u32::MAX) + 10_000;
    let event = large
        .add_mana(Seat::P0, None, ManaColor::Green, big_mana)
        .unwrap();
    assert!(matches!(
        event,
        Event::Mana {
            color: ManaColor::Green,
            amount,
            restricted: false,
            ..
        } if amount == big_mana
    ));
    assert_eq!(large.player(Seat::P0).mana()[ManaColor::Green], big_mana);
    assert!(matches!(
        large.try_relayout::<Small>(&t),
        Err(Misfit::ValueOutOfRange { .. })
    ));
}

#[test]
fn large_stack_x_memo_x_and_opt_number_exceed_32_bit_and_reject_small_relayout() {
    let (t, mut large) = dealt_large();
    let big_x: u64 = u64::from(u32::MAX) + 77;
    let slot = LargeSlot::from_index(0);
    large.board().place(slot, Zone::Stack).unwrap();
    let spell_ref = large.object_ref(slot);
    let mut entry = StackEntry::<Large>::new(StackItem::Spell {
        object: spell_ref,
        controller: Seat::P0,
        card: LargeCardIx::FIRST,
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    });
    entry.x = big_x;
    assert_eq!(spell_mana_value(&t, &entry), big_x);

    let mut sink = Sink::<Large>::default();
    large.put_on_stack(&mut sink, entry).unwrap();
    assert_eq!(large.stack()[0].x, big_x);
    assert!(matches!(
        large.try_relayout::<Small>(&t),
        Err(Misfit::ValueOutOfRange {
            quantity: "announced X",
            ..
        })
    ));

    // Memo::X > u32::MAX on a permanent.
    let (t2, mut memo_state) = dealt_large();
    let perm_slot = LargeSlot::from_index(0);
    memo_state
        .board()
        .place(perm_slot, Zone::Battlefield)
        .unwrap();
    memo_state.remember(perm_slot, Memo::X(big_x)).unwrap();
    assert_eq!(memo_state.x_of(perm_slot), big_x);
    assert!(matches!(
        memo_state.try_relayout::<Small>(&t2),
        Err(Misfit::ValueOutOfRange {
            quantity: "remembered X",
            ..
        })
    ));

    // Opt::Number > u32::MAX in a paused decision.
    let (t3, mut opt_state) = dealt_large();
    let question = Decision::<Large>::options(
        Seat::P0,
        DecisionKind::X,
        vec![Opt::Number(0), Opt::Number(big_x)],
        Prompt::new(Purpose::X),
    );
    opt_state.pending = Pending::Resolving(Resolving {
        record: Vec::new(),
        question,
        knowledge: Default::default(),
        hidden: 0,
        random: 0,
        asks_hidden: false,
        asks_payment: None,
    });
    assert!(matches!(
        opt_state.try_relayout::<Small>(&t3),
        Err(Misfit::ValueOutOfRange {
            quantity: "decision number",
            ..
        })
    ));
}

#[test]
fn number_traits_handle_64_bit_bounds_and_saturation() {
    fn assert_life<T: LifeNumber>() {}
    assert_life::<i16>();
    assert_life::<i64>();

    assert_eq!(u64::MAX.to_i64(), i64::MAX);
    assert_eq!(u64::MAX.to_u64(), u64::MAX);
    assert_eq!(u64::MAX.to_layout::<u64>(), Some(u64::MAX));
    assert_eq!(u64::MAX.to_layout::<u8>(), None);
    assert_eq!(i64::MAX.to_i32_saturating(), i32::MAX);
    assert_eq!(i64::MIN.to_i32_saturating(), i32::MIN);
    assert_eq!(u64::MAX.to_u32_saturating(), u32::MAX);
    assert_eq!(
        ManaCost::X.total(u64::from(u32::MAX) + 7),
        u64::from(u32::MAX) + 7
    );
    assert_eq!(ManaCost::X.total(u64::MAX), u64::MAX);
}
