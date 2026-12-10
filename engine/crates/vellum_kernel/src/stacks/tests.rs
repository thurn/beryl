//! Unit tests for copy-on-write token stacks, batched triggers, relayout rejection,
//! hashing stability, and invariants.

use std::hash::{DefaultHasher, Hash, Hasher};

use vellum_card::definition::Shape;
use vellum_card::effect::build::permanents;
use vellum_card::{
    Ability, CardDef, Condition, CounterKind, Effect, Face, FaceIx, Filter, Keywords, Objects, SpecIx,
    Types, Zone,
};

use super::{Batch, MAX_MULTIPLICITY, StackCount, TokenMultiplicity, TriggerBatch};
use crate::bitboard::Bitboard;
use crate::copiable::additions::Addition;
use crate::effects::{Continuous, LayerChange};
use crate::event::Sink;
use crate::fit::Misfit;
use crate::format::Format;
use crate::ids::{CardId, LargeCardIx, LargeSlot, Seat, Slot, SlotId};
use crate::layout::{Large, Small};
use crate::memos::Memo;
use crate::object::Derived;
use crate::profile::Profile;
use crate::rule_changes::fixtures::LOYALTY;
use crate::query::Copiable;
use crate::stack::{AbilityRef, PendingTrigger, StackEntry, StackItem, Target, TriggerInfo};
use crate::state::{State, ZoneKey};
use crate::store::Duration;
use crate::table::{CardTable, GameTable};
use crate::trackers::Tracker;
use crate::zone::Place;

static BEAR: CardDef = CardDef {
    name: "Test Bear",
    shape: Shape::Single,
    faces: &[Face {
        name: "Test Bear",
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A planeswalker whose abilities read the `EnteredThisTurn` and `AttackedThisTurn` trackers, so
/// that a game with it in the deck is allowed to keep both (the invariant check rejects a
/// tracker that no card of the game reads).
static WALKER: CardDef = CardDef {
    name: "Test Walker",
    shape: Shape::Single,
    faces: &[Face {
        name: "Test Walker",
        types: Types::PLANESWALKER,
        loyalty: Some(3),
        abilities: &[
            Ability::rule_change(&LOYALTY).only_if(&Condition::EnteredThisTurn(Objects::This)),
            Ability::loyalty(1).effect(&Effect::Untap(permanents(Filter::AttackedThisTurn))),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static TEST_CARDS: CardTable = CardTable::new(&[&BEAR, &WALKER]);

fn dealt_large() -> (GameTable, State<Large>) {
    let deck: &[(u8, &str)] = &[(59, "Test Bear"), (1, "Test Walker")];
    let t = GameTable::new(Format::CONSTRUCTED, &TEST_CARDS, [deck, deck]).unwrap();
    let s = State::<Small>::new(&t, 11, Profile::EXACT).unwrap();
    (t, s.widen())
}

fn free_pool_slot(s: &State<Large>) -> LargeSlot {
    LargeSlot::pool()
        .find(|&slot| s.object(slot).zone() == Zone::Nowhere)
        .expect("free pool slot")
}

fn make_battlefield_stack(
    t: &GameTable,
    s: &mut State<Large>,
    owner: Seat,
    count: u64,
    what: Copiable<Large>,
) -> LargeSlot {
    let slot = free_pool_slot(s);
    s.make_token_stack(t, slot, owner, what, count).unwrap();
    s.move_object(&mut Sink::off(), slot, Zone::Battlefield, Place::Top)
        .unwrap();
    let bf_idx = s.battlefield_position(slot).unwrap();
    s.derived[bf_idx] = Derived {
        power: 2,
        toughness: 2,
        types: Types::CREATURE,
        controller: owner,
        ..Derived::default()
    };
    s.flags.derived_dirty = false;
    slot
}

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

#[test]
fn make_token_stack_counts_one_million_in_one_large_slot() {
    let (t, mut s) = dealt_large();
    let card = LargeCardIx::FIRST;
    let slot = make_battlefield_stack(&t, &mut s, Seat::P0, 1_000_000, Copiable::of_card(card));

    assert!(s.has_stacks());
    assert_eq!(s.battlefield().len(), 1);
    assert_eq!(s.multiplicity(slot), 1_000_000);

    let bf_bits = s.zone(ZoneKey::Of(Seat::P0, Zone::Battlefield));
    assert_eq!(bf_bits.count(), 1);
    assert_eq!(s.count_objects(bf_bits), 1_000_000);
    assert_eq!(s.sum_objects(bf_bits, |_| 1), 1_000_000);
    assert_eq!(s.sum_objects(bf_bits, |_| 3), 3_000_000);
    s.check_invariants(&t).unwrap();

    // Small rejects any token stack with count > 1.
    let mut small = State::<Small>::new(&t, 11, Profile::EXACT).unwrap();
    let small_slot = Slot::pool()
        .find(|&sl| small.object(sl).zone() == Zone::Nowhere)
        .unwrap();
    assert!(
        small
            .make_token_stack(
                &t,
                small_slot,
                Seat::P0,
                Copiable::of_card(CardId::FIRST),
                2
            )
            .is_err()
    );
    assert!(!small.has_stacks());
}

#[test]
fn split_token_stack_preserves_all_stores_and_invariants() {
    let (t, mut s) = dealt_large();
    let card = LargeCardIx::FIRST;
    // Build a token copy with an addition so `Continuous::Copy` is attached via `Affects::Object`.
    let what = Copiable::of_card(card)
        .with_addition(Addition::every_ability(card, FaceIx::FRONT))
        .unwrap();
    let slot = make_battlefield_stack(&t, &mut s, Seat::P0, 1_000_000, what);

    // Add a LockedIn set effect, an Affects::Object layer effect, a memo, a tracker, and counters.
    let locked_set = s.permanents();
    s.start_effect_on_set(
        card,
        locked_set,
        &[LayerChange::AddKeywords(Keywords::HASTE)],
        Duration::EndOfTurn,
    )
    .unwrap();
    let perm = s.permanent(s.object_ref(slot)).unwrap();
    s.start_effect(
        card,
        Continuous::Layer(perm, LayerChange::AddKeywords(Keywords::FLYING)),
        Duration::EndOfTurn,
    )
    .unwrap();
    s.remember(slot, Memo::X(7)).unwrap();
    s.trackers.set(Tracker::EnteredThisTurn, slot, true);
    s.trackers.set(Tracker::AttackedThisTurn, slot, true);
    let obj = s.current(s.object_ref(slot)).unwrap();
    let _ = s.add_counters(obj, CounterKind::PlusOne, 3, false).unwrap();
    let _ = s.add_counters(obj, CounterKind::Charge, 4, false).unwrap();
    s.flags.derived_dirty = false;

    let new_slot = s.split_token_stack(slot, 1).unwrap();
    assert_ne!(new_slot, slot);
    assert_eq!(s.multiplicity(slot), 999_999);
    assert_eq!(s.multiplicity(new_slot), 1);
    assert!(s.stacked.contains(slot));
    assert!(!s.stacked.contains(new_slot));

    let bf_bits = s.zone(ZoneKey::Of(Seat::P0, Zone::Battlefield));
    assert_eq!(bf_bits.count(), 2);
    assert_eq!(s.count_objects(bf_bits), 1_000_000);

    // Knowledge copied.
    assert!(s.knows(Seat::P0, new_slot));
    assert!(s.knows(Seat::P1, new_slot));

    // Trackers copied.
    assert!(s.tracked(Tracker::EnteredThisTurn, new_slot));
    assert!(s.tracked(Tracker::AttackedThisTurn, new_slot));
    // No card of this table reads these trackers, which the invariants reject, so they are
    // cleared once the copy is checked.
    for tracker in [Tracker::EnteredThisTurn, Tracker::AttackedThisTurn] {
        for kept in [slot, new_slot] {
            s.trackers.set(tracker, kept, false);
        }
    }

    // Memos copied.
    assert_eq!(s.x_of(new_slot), 7);

    // Counters (both inline +1/+1 and table Charge) copied.
    assert_eq!(s.counters_of(new_slot, CounterKind::PlusOne), 3);
    assert_eq!(s.counters_of(new_slot, CounterKind::Charge), 4);

    // LockedIn sets and Affects::Object continuous effects (including Copy) copied.
    let effects_on_new: Vec<_> = s.effects_on(new_slot).iter().collect();
    assert_eq!(effects_on_new.len(), 3);
    assert_eq!(s.copiable(new_slot), s.copiable(slot));
    assert!(s.keyed.contains(new_slot));

    // Full invariants pass.
    s.check_invariants(&t).unwrap();

    // Splitting again into two stacks keeps both in `stacked`.
    let split_stack = s.split_token_stack(slot, 500_000).unwrap();
    assert_eq!(s.multiplicity(slot), 499_999);
    assert_eq!(s.multiplicity(split_stack), 500_000);
    assert!(s.stacked.contains(slot));
    assert!(s.stacked.contains(split_stack));
    assert_eq!(
        s.count_objects(s.zone(ZoneKey::Of(Seat::P0, Zone::Battlefield))),
        1_000_000
    );
    s.check_invariants(&t).unwrap();
}

#[test]
fn coalesce_token_stacks_merges_identical_and_frees_pool_slot() {
    let (t, mut s) = dealt_large();
    let card = LargeCardIx::FIRST;
    let slot_a = make_battlefield_stack(&t, &mut s, Seat::P0, 400_000, Copiable::of_card(card));
    let slot_b = s.split_token_stack(slot_a, 150_000).unwrap();
    let slot_c = s.split_token_stack(slot_a, 1).unwrap();

    assert_eq!(s.battlefield().len(), 3);
    assert_eq!(s.object(slot_b).zone(), Zone::Battlefield);
    assert_eq!(s.object(slot_c).zone(), Zone::Battlefield);

    // Create a fourth token with a different timestamp — must NOT merge.
    let slot_diff_ts = make_battlefield_stack(&t, &mut s, Seat::P0, 5, Copiable::of_card(card));
    assert_ne!(
        s.object(slot_a).timestamp(),
        s.object(slot_diff_ts).timestamp()
    );

    s.coalesce_token_stacks(|_, _| true);

    assert_eq!(s.battlefield().len(), 2);
    assert_eq!(s.multiplicity(slot_a), 400_000);
    assert_eq!(s.multiplicity(slot_diff_ts), 5);
    // Freed pool slots returned to Zone::Nowhere with multiplicity reset to 1.
    assert_eq!(s.object(slot_b).zone(), Zone::Nowhere);
    assert_eq!(s.object(slot_c).zone(), Zone::Nowhere);
    assert_eq!(s.multiplicity(slot_b), 1);
    assert_eq!(s.multiplicity(slot_c), 1);
    s.check_invariants(&t).unwrap();
}

#[test]
fn coalesce_token_stacks_skips_tokens_rejected_by_predicate() {
    let (t, mut s) = dealt_large();
    let card = LargeCardIx::FIRST;
    let slot_a = make_battlefield_stack(&t, &mut s, Seat::P0, 2, Copiable::of_card(card));
    let slot_b = s.split_token_stack(slot_a, 1).unwrap();
    assert_eq!(s.battlefield().len(), 2);

    s.coalesce_token_stacks(|_, _| false);

    assert_eq!(s.battlefield().len(), 2);
    assert_eq!(s.multiplicity(slot_a), 1);
    assert_eq!(s.multiplicity(slot_b), 1);
    s.check_invariants(&t).unwrap();
}

#[test]
fn try_relayout_small_rejects_stacked_tokens_and_batched_triggers() {
    let (t, mut s) = dealt_large();
    let card = LargeCardIx::FIRST;
    let slot = make_battlefield_stack(&t, &mut s, Seat::P0, 10, Copiable::of_card(card));

    assert_eq!(s.try_relayout::<Small>(&t), Err(Misfit::TokenStack));

    // Moving the token off the battlefield resets multiplicity to 1 so Small fits again.
    s.move_object(&mut Sink::off(), slot, Zone::Graveyard, Place::Top)
        .unwrap();
    s.flags.derived_dirty = false;
    assert!(!s.has_stacks());
    assert!(s.try_relayout::<Small>(&t).is_ok());

    // Batched PendingTrigger rejects Small relayout.
    let mut tr = PendingTrigger::<Large> {
        of: AbilityRef::default(),
        info: TriggerInfo::default(),
        words: None,
        batch: Batch::of(5, false).unwrap(),
    };
    s.queue_trigger(tr).unwrap();
    assert_eq!(s.try_relayout::<Small>(&t), Err(Misfit::BatchedTrigger));
    s.take_trigger(0);

    // per_member == true with count == 1 also rejects Small relayout.
    tr.batch = Batch::of(1, true).unwrap();
    s.queue_trigger(tr).unwrap();
    assert_eq!(s.try_relayout::<Small>(&t), Err(Misfit::BatchedTrigger));
    s.take_trigger(0);
    assert!(s.try_relayout::<Small>(&t).is_ok());

    // Batched StackEntry rejects Small relayout.
    let mut entry = StackEntry::<Large>::new(StackItem::Triggered {
        of: AbilityRef::default(),
        info: TriggerInfo::default(),
    });
    entry.batch = Batch::of(3, false).unwrap();
    s.put_on_stack(&mut Sink::off(), entry).unwrap();
    assert_eq!(s.try_relayout::<Small>(&t), Err(Misfit::BatchedTrigger));
    s.take_top_of_stack();
    assert!(s.try_relayout::<Small>(&t).is_ok());
}

#[test]
fn unstacked_hash_unchanged_and_stacked_hash_differs() {
    let (t, mut s1) = dealt_large();
    let card = LargeCardIx::FIRST;
    let slot = make_battlefield_stack(&t, &mut s1, Seat::P0, 1, Copiable::of_card(card));
    let mut s2 = s1.clone();

    assert_eq!(hash_of(&s1), hash_of(&s2));

    // Changing multiplicity to > 1 changes the hash.
    s2.object_mut(slot).multiplicity = StackCount::of(2).unwrap();
    s2.stacked.insert(slot);
    assert_ne!(hash_of(&s1), hash_of(&s2));

    // Signature normalizes multiplicity to 1.
    assert_eq!(s1.signature(slot), s2.signature(slot));
}

#[test]
fn invariants_catch_named_stacked_token() {
    let (t, mut s) = dealt_large();
    let card = LargeCardIx::FIRST;
    let slot = make_battlefield_stack(&t, &mut s, Seat::P0, 5, Copiable::of_card(card));
    s.check_invariants(&t).unwrap();

    // Targeting the stacked token makes it `named()`, which violates stacked invariants.
    let mut entry = StackEntry::<Large>::new(StackItem::Triggered {
        of: AbilityRef::default(),
        info: TriggerInfo::default(),
    });
    entry
        .targets
        .push(Target::object(SpecIx::new(0), s.object_ref(slot)));
    s.put_on_stack(&mut Sink::off(), entry).unwrap();
    assert!(s.check_invariants(&t).is_err());
}

#[test]
fn multiplicity_caps_at_i64_max() {
    assert_eq!(StackCount::of(u64::MAX).unwrap().get(), MAX_MULTIPLICITY);
    assert!(StackCount::of(0).is_none());
    assert_eq!(Batch::of(u64::MAX, true).unwrap().count(), MAX_MULTIPLICITY);
    assert!(Batch::of(0, false).is_none());

    let (t, mut s) = dealt_large();
    let card = LargeCardIx::FIRST;
    let a = make_battlefield_stack(
        &t,
        &mut s,
        Seat::P0,
        MAX_MULTIPLICITY,
        Copiable::of_card(card),
    );
    let b = make_battlefield_stack(
        &t,
        &mut s,
        Seat::P0,
        MAX_MULTIPLICITY,
        Copiable::of_card(card),
    );
    let bits = Bitboard::single(a) | Bitboard::single(b);
    assert_eq!(s.count_objects(bits), MAX_MULTIPLICITY);
    assert_eq!(s.object(a).face(), FaceIx::FRONT);
}
