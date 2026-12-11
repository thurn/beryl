//! Games that outgrow a width: more permanents than a byte numbers, more effects on them
//! than a fixed list holds. Each either plays right or stalls into [`Large`]; none plays on
//! wrong.

use crate::facade::bitboard::Bitboard;
use crate::facade::card::{
    Ability, Amount, Effect, FaceIx, Objects, Players, Stop, Subtype, Types,
};
use crate::facade::combat::damage;
use crate::facade::fixed::Full;
use crate::facade::game::Game;
use crate::facade::ids::{Seat, SlotId};
use crate::facade::interpret::Run;
use crate::facade::replacement::event::{self, Event, Reason, Recipient};
use crate::facade::resolution::Resolution;
use crate::facade::state::{
    AbilityRef, Continuous, CounterKind, Duration, LayerChange, PendingTrigger, Shield,
    ShieldLimit, ShieldScope, Subject, TurnStep, Zone,
};
use crate::facade::{
    GameTable, Large, Layout, Outcome, Replay, Scratch, StallReason, State, Step,
    continuous::layers, next, stack::trigger,
};

use super::events::{find, game};

/// Puts a card named `name` from the player's library or hand onto the battlefield.
fn put<L: Layout>(s: &mut State<L>, t: &GameTable, player: Seat, name: &str) -> L::Slot {
    let slot = find(s, t, player, name);
    let sink = &mut Scratch::new().events;
    event::move_one(s, t, sink, slot, Zone::Battlefield, Reason::Effect).unwrap();
    slot
}

/// The game-table card of the permanent in `slot`.
fn card_of<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> L::Card {
    s.copiable(slot).record(t).0
}

/// `count` tokens of `card` on the battlefield under `owner`, in the order they entered.
fn tokens<L: Layout>(s: &mut State<L>, owner: Seat, card: L::Card, count: usize) -> Vec<L::Slot> {
    (0..count)
        .map(|_| {
            s.board()
                .place_token(owner, card, FaceIx::FRONT, &[])
                .unwrap()
        })
        .collect()
}

fn set_of<S: SlotId>(slots: &[S]) -> Bitboard<S> {
    slots.iter().copied().collect()
}

fn refresh<L: Layout>(s: &mut State<L>, t: &GameTable) {
    layers::refresh(s, t, &mut Scratch::new().events).unwrap();
}

fn power_and_toughness<L: Layout>(s: &State<L>, slot: L::Slot) -> (L::Pt, L::Pt) {
    (s.derived(slot).power, s.derived(slot).toughness)
}

/// Each shield prevents one damage ([CR 615.7]): "Preventing 1 damage reduces the
/// remaining shield by 1." Seventeen shields require `Large` to consider and apply them all.
///
/// [CR 615.7]: https://yawgatog.com/resources/magic-rules/#R6157
#[test]
fn damage_uses_more_than_sixteen_shields_in_large() {
    let (t, mut small, player) = game();
    let source = put(&mut small, &t, player, "Test Bear");
    let card = card_of(&small, &t, source);
    let shield = Shield {
        limit: ShieldLimit::Next(1),
        scope: ShieldScope::To,
        from: None,
    };
    for _ in 0..17 {
        small
            .start_effect(
                card,
                Continuous::Prevent(Subject::Player(player), shield),
                Duration::EndOfTurn,
            )
            .unwrap();
    }
    let mut large = small.widen();
    let reference = small.object_ref(source);
    let mut scratch = Scratch::new();
    assert_eq!(
        damage::deal(
            &mut Game::new(&mut small, &t, &mut scratch.events),
            reference,
            Recipient::Player(player),
            20,
            false,
        ),
        Err(crate::facade::fixed::Full::here())
    );

    let reference = large.object_ref(source.to().unwrap());
    let mut scratch = Scratch::new();
    assert_eq!(
        damage::deal(
            &mut Game::new(&mut large, &t, &mut scratch.events),
            reference,
            Recipient::Player(player),
            20,
            false,
        ),
        Ok(3)
    );
    assert!(!large.has_prevention_shields());
}

#[test]
fn a_shield_after_256_other_effects_still_prevents_damage() {
    let (t, mut s, player) = game();
    let source = put(&mut s, &t, player, "Test Bear");
    let mut large = s.widen();
    let source = source.to().unwrap();
    let card = card_of(&large, &t, source);
    let reference = large.object_ref(source);
    let shield = Shield {
        limit: ShieldLimit::NextTime,
        scope: ShieldScope::To,
        from: None,
    };
    for _ in 0..256 {
        large
            .start_effect(
                card,
                Continuous::Prevent(Subject::Player(player), shield),
                Duration::EndOfTurn,
            )
            .unwrap();
    }
    large
        .start_effect(
            card,
            Continuous::Prevent(Subject::Object(reference), shield),
            Duration::EndOfTurn,
        )
        .unwrap();
    let mut scratch = Scratch::new();
    assert_eq!(
        damage::deal(
            &mut Game::new(&mut large, &t, &mut scratch.events),
            reference,
            Recipient::Permanent(reference),
            2,
            false,
        ),
        Ok(0)
    );
    assert_eq!(large.effects().len(), 256);
}

#[test]
fn every_member_of_three_locked_in_sets_gets_all_three_effects() {
    // One effect is one entry of the layers' list, whatever it changes: 360 changes to
    // permanents, in a list of 192. `Small` has only 55 slots for tokens after two 100-card
    // decks' slots, so the 120 tokens need `Large`.
    let (t, small, p) = game();
    let mut s: State<Large> = small.widen();
    let bear = put(&mut s, &t, p, "Test Bear");
    let card = card_of(&s, &t, bear);
    let bears = tokens(&mut s, p, card, 120);
    for _ in 0..3 {
        let change = LayerChange::ModifyPt(1, 1);
        s.start_effect_on_set(
            card,
            s.permanents_in(set_of(&bears)),
            &[change],
            Duration::Indefinite,
        )
        .unwrap();
    }
    refresh(&mut s, &t);
    for &slot in &bears {
        assert_eq!(power_and_toughness(&s, slot), (5, 5));
    }
    assert_eq!(power_and_toughness(&s, bear), (2, 2), "not of the sets");
}

#[test]
fn more_static_abilities_than_the_list_holds_stall_into_large_and_apply_there() {
    // 64 Auras of three static abilities each fill the list's 192 places; the 65th, on the
    // land, has none. It is not left out: the game stalls and goes on in `Large`. (In `Small`
    // the seventeenth Aura's grant of crew already has no row in the table of grants, which
    // stalls the game as well.) The land enters before the tokens, as its move refreshes the
    // layers.
    // `Small` has only 55 slots for tokens, so the 64 Auras are built in `Large`; the stall in
    // `Small` is shown with seventeen Auras, which already overflow its table of grants.
    let (t, mut small, p) = game();
    let bear = put(&mut small, &t, p, "Test Bear");
    let aura = put(&mut small, &t, p, "Test Reconfiguration");
    small.board().attach(aura, bear);
    let land = put(&mut small, &t, p, "Test Land");
    let card = card_of(&small, &t, aura);
    for more in tokens(&mut small, p, card, 15) {
        small.board().attach(more, bear);
    }
    let last = tokens(&mut small, p, card, 1)[0];
    small.board().attach(last, land);
    assert_eq!(
        next(&mut small, &t, &mut Scratch::new(), &mut Replay),
        Step::Over(Outcome::Stalled(StallReason::Capacity))
    );

    let (t, small, p) = game();
    let mut large: State<Large> = small.widen();
    let bear = put(&mut large, &t, p, "Test Bear");
    let aura = put(&mut large, &t, p, "Test Reconfiguration");
    large.board().attach(aura, bear);
    let land = put(&mut large, &t, p, "Test Land");
    let card = card_of(&large, &t, aura);
    for more in tokens(&mut large, p, card, 63) {
        large.board().attach(more, bear);
    }
    let last = tokens(&mut large, p, card, 1)[0];
    large.board().attach(last, land);
    let step = next(&mut large, &t, &mut Scratch::new(), &mut Replay);
    assert!(matches!(step, Step::Decide(_)), "the game goes on");
    for slot in [bear, land] {
        let derived = large.derived(slot.to().unwrap());
        assert_eq!(derived.types, Types::ARTIFACT);
        assert!(derived.subtypes.contains(t.subtypes(), Subtype::Vehicle));
    }
}

#[test]
fn an_effect_on_the_301st_permanent_changes_it_and_no_other() {
    let (t, small, p) = game();
    let mut s: State<Large> = small.widen();
    let bear = put(&mut s, &t, p, "Test Bear");
    let card = card_of(&s, &t, bear);
    tokens(&mut s, p, card, 300);
    assert_eq!(s.battlefield().len(), 301);
    let pumped = s.battlefield()[300];
    let change = Continuous::Layer(s.permanent_at(pumped).unwrap(), LayerChange::ModifyPt(3, 3));
    s.start_effect(card, change, Duration::Indefinite).unwrap();
    refresh(&mut s, &t);
    for (position, &slot) in s.battlefield().iter().enumerate() {
        let expected = if slot == pumped { (5, 5) } else { (2, 2) };
        assert_eq!(power_and_toughness(&s, slot), expected, "at {position}");
    }

    // A static ability reaches as far: an Aura on the permanent at position 299.
    let aura = put(&mut s, &t, p, "Test Reconfiguration");
    let enchanted = s.battlefield()[299];
    s.board().attach(aura, enchanted);
    refresh(&mut s, &t);
    for (position, &slot) in s.battlefield().iter().enumerate() {
        let expected = match slot {
            slot if slot == enchanted => Types::ARTIFACT,
            slot if slot == aura => Types::ENCHANTMENT,
            _ => Types::CREATURE,
        };
        assert_eq!(s.derived(slot).types, expected, "at {position}");
    }
}

#[test]
fn a_trigger_counting_three_hundred_objects_reads_no_wrapped_count() {
    let (t, small, p) = game();
    let mut s: State<Large> = small.widen();
    put(&mut s, &t, p, "Test Adeline");
    put(&mut s, &t, p, "Test Staff");
    let card = s.card_behind(find(&s, &t, p, "Test Bear")).unwrap();
    let bears = set_of(&tokens(&mut s, p, card, 300));
    refresh(&mut s, &t);
    let waiting = s.triggers().len();

    // "Whenever you attack": the attackers declared.
    let attack = Event::Attack {
        player: p,
        attackers: bears,
    };
    trigger::match_event(&mut s, &t, &attack).unwrap();
    // "Whenever you create one or more creature tokens": the tokens created.
    let created = Event::TokensCreated {
        controller: p,
        tokens: bears,
    };
    trigger::match_event(&mut s, &t, &created).unwrap();
    let amounts: Vec<u64> = (s.triggers()[waiting..].iter())
        .map(|trigger| trigger.info.amount)
        .collect();
    assert_eq!(amounts, [300, 300]);
}

#[test]
fn power_reaching_128_through_counters_stalls_in_small_and_is_exact_in_large() {
    let (t, mut small, p) = game();
    let bear = put(&mut small, &t, p, "Test Bear");
    let object = small.current(small.object_ref(bear)).unwrap();
    let _ = small
        .add_counters(object, CounterKind::PlusOne, 126, true)
        .unwrap();
    let mut large: State<Large> = small.widen();
    assert_eq!(
        next(&mut small, &t, &mut Scratch::new(), &mut Replay),
        Step::Over(Outcome::Stalled(StallReason::Capacity))
    );
    let step = next(&mut large, &t, &mut Scratch::new(), &mut Replay);
    assert!(matches!(step, Step::Decide(_)), "the game goes on");
    assert_eq!(power_and_toughness(&large, bear.to().unwrap()), (128, 128));

    // Negative overflow past `i8::MIN` (-128) widens the same way.
    let (t, mut small, p) = game();
    let bear = put(&mut small, &t, p, "Test Bear");
    let object = small.current(small.object_ref(bear)).unwrap();
    let _ = small
        .add_counters(object, CounterKind::MinusOne, 131, true)
        .unwrap();
    let mut large: State<Large> = small.widen();
    assert_eq!(
        layers::refresh(&mut small, &t, &mut Scratch::new().events),
        Err(crate::facade::fixed::Full::here())
    );
    refresh(&mut large, &t);
    assert_eq!(
        power_and_toughness(&large, bear.to().unwrap()),
        (-129, -129)
    );
}

#[test]
fn power_reaching_128_through_a_pump_stalls_in_small_and_is_exact_in_large() {
    let (t, mut small, p) = game();
    let bear = put(&mut small, &t, p, "Test Bear");
    let card = card_of(&small, &t, bear);
    let perm = small.permanent_at(bear).unwrap();
    for _ in 0..2 {
        let change = Continuous::Layer(perm, LayerChange::ModifyPt(63, 0));
        small
            .start_effect(card, change, Duration::EndOfTurn)
            .unwrap();
    }
    let mut large: State<Large> = small.widen();
    assert_eq!(
        next(&mut small, &t, &mut Scratch::new(), &mut Replay),
        Step::Over(Outcome::Stalled(StallReason::Capacity))
    );
    let step = next(&mut large, &t, &mut Scratch::new(), &mut Replay);
    assert!(matches!(step, Step::Decide(_)), "the game goes on");
    assert_eq!(power_and_toughness(&large, bear.to().unwrap()), (128, 2));
}

#[test]
fn counters_reaching_256_stall_in_small_and_are_exact_in_large() {
    let (t, mut small, p) = game();
    let bear = put(&mut small, &t, p, "Test Bear");
    let object = small.current(small.object_ref(bear)).unwrap();
    let _ = small
        .add_counters(object, CounterKind::Lore, 200, false)
        .unwrap();
    let mut large: State<Large> = small.widen();

    assert_eq!(
        small.add_counters(object, CounterKind::Lore, 56, false),
        Err(crate::facade::fixed::Full::here())
    );
    let large_bear = bear.to().unwrap();
    let large_obj = large.current(large.object_ref(large_bear)).unwrap();
    let _ = large
        .add_counters(large_obj, CounterKind::Lore, 56, false)
        .unwrap();
    assert_eq!(large.counters_of(large_bear, CounterKind::Lore), 256);
}

#[test]
fn marked_damage_reaching_256_stalls_in_small_and_is_exact_in_large() {
    let (t, mut small, p) = game();
    let bear = put(&mut small, &t, p, "Test Bear");
    let perm = small.permanent_at(bear).unwrap();
    let source = small.object_ref(bear);
    let _ = small.mark_damage(source, perm, 200, false).unwrap();
    let mut large: State<Large> = small.widen();

    assert_eq!(
        small.mark_damage(source, perm, 56, false),
        Err(crate::facade::fixed::Full::here())
    );

    // Give the creature 300 toughness in `Large` so 256 marked damage is nonlethal.
    let large_bear = bear.to().unwrap();
    let card = card_of(&large, &t, large_bear);
    let large_perm = large.permanent_at(large_bear).unwrap();
    let change = Continuous::Layer(large_perm, LayerChange::ModifyPt(0, 298));
    large
        .start_effect(card, change, Duration::EndOfTurn)
        .unwrap();
    refresh(&mut large, &t);
    assert_eq!(power_and_toughness(&large, large_bear), (2, 300));
    let large_perm = large.permanent_at(large_bear).unwrap();
    let _ = large
        .mark_damage(large.object_ref(large_bear), large_perm, 56, false)
        .unwrap();
    assert_eq!(large.object(large_bear).damage(), 256);
    let step = next(&mut large, &t, &mut Scratch::new(), &mut Replay);
    assert!(matches!(step, Step::Decide(_)), "the game goes on");
    assert!(large.object(large_bear).on_battlefield());
    assert_eq!(large.object(large_bear).damage(), 256);
}

#[test]
fn mana_pool_reaching_256_stalls_in_small_and_is_exact_in_large() {
    let (t, mut small, p) = game();
    let _ = small
        .add_mana(p, None, crate::facade::card::ManaColor::Blue, 200)
        .unwrap();
    let mut large: State<Large> = small.widen();

    assert_eq!(
        small.add_mana(p, None, crate::facade::card::ManaColor::Blue, 56),
        Err(crate::facade::fixed::Full::here())
    );
    let _ = large
        .add_mana(p, None, crate::facade::card::ManaColor::Blue, 56)
        .unwrap();
    assert_eq!(
        large.player(p).mana()[crate::facade::card::ManaColor::Blue],
        256
    );
    let _ = t;
}

#[test]
fn stack_mana_value_counts_every_x_and_checks_narrow_effect_amounts() {
    use crate::facade::state::{StackEntry, StackItem, TargetPlaces};
    use vellum_card::{CardDef, Castings, Face, ManaCost, Words, card};
    use vellum_kernel::filter::{Evaluate, Filter, matches_cast_face};
    use vellum_kernel::format::Format;

    const COST: ManaCost = ManaCost {
        x: 2,
        ..ManaCost::generic(1)
    };
    static ABILITY: Ability = Ability::spell();
    const FACE: Face = Face::EMPTY.cost(COST).types(Types::INSTANT);
    static SPELL: CardDef = card("Test Double X", &[FACE]);
    static CARDS: crate::facade::CardTable = crate::facade::CardTable::new(&[&SPELL]);

    let deck = &[(1, SPELL.name)];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let p = Seat::P0;
    let mut small = State::new(&t, 1, crate::facade::Profile::EXACT).unwrap();
    let slot = find(&small, &t, p, SPELL.name);
    small.board().place(slot, Zone::Stack).unwrap();
    let entry = StackEntry {
        x: 150,
        ..StackEntry::new(StackItem::Spell {
            object: small.object_ref(slot),
            card: card_of(&small, &t, slot),
            face: FaceIx::FRONT,
            controller: p,
            costs: Castings::NONE,
        })
    };
    let mut scratch = Scratch::new();
    small.put_on_stack(&mut scratch.events, entry).unwrap();

    let filter = Filter::ManaValueAtMost(255);
    assert_eq!(small.mana_value(&t, slot), 301);
    assert!(!filter.matches(&small, &t, slot, p, &Words::NONE));
    assert!(!matches_cast_face(&filter, &FACE, p, &Words::NONE, 150));

    let mut large = small.widen();
    let mut narrow_resolution = Resolution::new(entry, &ABILITY, TargetPlaces::default(), None);
    let mut game = Game::new(&mut small, &t, &mut scratch.events);
    let run = Run::new(&mut game, &mut narrow_resolution);
    let value = Amount::ManaValue(Objects::This);
    assert_eq!(run.scene().amount(value), Err(Full::here()));

    let mut scratch = Scratch::new();
    let mut wide_resolution = Resolution::new(
        large.stack()[0].clone(),
        &ABILITY,
        TargetPlaces::default(),
        None,
    );
    let mut game = Game::new(&mut large, &t, &mut scratch.events);
    let run = Run::new(&mut game, &mut wide_resolution);
    assert_eq!(run.scene().amount(value), Ok(301));
}

#[test]
fn split_card_mana_value_counts_both_halves_above_255() {
    use vellum_card::definition::Shape;
    use vellum_card::{CardDef, Face, ManaCost, Words, card_with_shape};
    use vellum_kernel::filter::{Evaluate, Filter, matches_outside};
    use vellum_kernel::format::Format;

    const SPLIT: Shape = Shape::Split { fuse: false };
    static CARD: CardDef = card_with_shape(
        "Test Expensive Split",
        SPLIT,
        &[
            Face::EMPTY
                .cost(ManaCost::generic(200))
                .types(Types::INSTANT)
                .for_shape(SPLIT, FaceIx::FRONT),
            Face::EMPTY
                .cost(ManaCost::generic(100))
                .types(Types::INSTANT)
                .for_shape(SPLIT, FaceIx::BACK),
        ],
    );
    static CARDS: crate::facade::CardTable = crate::facade::CardTable::new(&[&CARD]);
    let deck = &[(1, CARD.name)];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let s = State::new(&t, 1, crate::facade::Profile::EXACT).unwrap();
    let p = Seat::P0;
    let slot = find(&s, &t, p, CARD.name);
    let filter = Filter::ManaValueAtMost(255);
    assert_eq!(s.mana_value(&t, slot), 300);
    assert!(!filter.matches(&s, &t, slot, p, &Words::NONE));
    assert!(!matches_outside(&filter, &CARD, p, &Words::NONE, 0));
}

#[test]
fn life_past_i16_max_gained_in_steps_stalls_in_small_and_is_exact_in_large() {
    let (_, mut small, p) = game();
    // Starting life is 20; gain 200 life 163 times to reach 32,620, then 140 to reach 32,760.
    for _ in 0..163 {
        let _ = small.gain_life(p, 200).unwrap();
    }
    let _ = small.gain_life(p, 140).unwrap();
    assert_eq!(small.player(p).life(), 32_760);
    let mut large: State<Large> = small.widen();

    assert_eq!(
        small.gain_life(p, 10),
        Err(crate::facade::fixed::Full::here())
    );
    let _ = large.gain_life(p, 10).unwrap();
    assert_eq!(large.player(p).life(), 32_770);
}

/// A `Small` game whose permanents were granted abilities, widened, is the game its `Large`
/// recompute gives: the same table of grants in the same order, and the same bits.
#[test]
fn a_game_with_grants_widens_to_the_large_one() {
    let (mut g, _) = super::grants::grunt();
    super::grants::give(&mut g, "Test Banner", 3);
    super::grants::give(&mut g, "Test Pennant", 1);
    super::grants::give(&mut g, "Test Grunt", 2);
    refresh(&mut g.s, &g.t);
    assert_eq!(g.s.grant_rows().len(), 4);
    let widened = g.s.widen();
    let mut large = widened.clone();
    large.forget_derived();
    refresh(&mut large, &g.t);
    assert_eq!(large.first_difference(&widened), None);
}

#[test]
fn a_small_state_with_quantities_widens_to_the_large_one() {
    fn build<L: Layout>(t: &GameTable, mut s: State<L>, p: Seat) -> State<L> {
        let bear = put(&mut s, t, p, "Test Bear");
        let card = card_of(&s, t, bear);
        let perm = s.permanent_at(bear).unwrap();
        let change = Continuous::Layer(perm, LayerChange::ModifyPt(L::Pt::from(3), L::Pt::from(2)));
        s.start_effect(card, change, Duration::EndOfTurn).unwrap();
        let object = s.current(s.object_ref(bear)).unwrap();
        let _ = s
            .add_counters(object, CounterKind::PlusOne, 2.into(), true)
            .unwrap();
        let _ = s
            .add_counters(object, CounterKind::Lore, 3.into(), false)
            .unwrap();
        refresh(&mut s, t);
        let perm = s.permanent_at(bear).unwrap();
        let _ = s
            .mark_damage(s.object_ref(bear), perm, 1.into(), false)
            .unwrap();
        let _ = s
            .add_mana(
                p,
                None,
                crate::facade::card::ManaColor::Blue,
                L::Mana::from(4),
            )
            .unwrap();
        let _ = s.gain_life(p, L::Life::from(5_i16)).unwrap();
        let _ = s.lose_life(s.next_player(p), L::Life::from(3_i16)).unwrap();
        refresh(&mut s, t);
        s
    }

    let (t, small, p) = game();
    let large = small.widen();
    let small = build(&t, small, p);
    let large = build(&t, large, p);
    let widened = small.widen();
    assert_eq!(widened.first_difference(&large), None);
    assert_eq!(widened, large);
}

#[test]
fn a_large_state_with_200_power_does_not_narrow() {
    let (t, small, p) = game();
    let mut large: State<Large> = small.widen();
    let bear = put(&mut large, &t, p, "Test Bear");
    let card = card_of(&large, &t, bear);
    let perm = large.permanent_at(bear).unwrap();
    for _ in 0..2 {
        let change = Continuous::Layer(perm, LayerChange::ModifyPt(99, 0));
        large
            .start_effect(card, change, Duration::EndOfTurn)
            .unwrap();
    }
    refresh(&mut large, &t);
    assert_eq!(power_and_toughness(&large, bear), (200, 2));
    let err = large.try_relayout::<vellum_kernel::Small>(&t).unwrap_err();
    assert_eq!(
        err,
        vellum_kernel::Misfit::ValueOutOfRange {
            quantity: "power",
            value: 200,
            min: i64::from(i8::MIN),
            max: i64::from(i8::MAX),
        }
    );
    assert!(err.to_string().contains("power"));
    assert!(err.to_string().contains("200"));
}

fn resolve<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    source: L::Slot,
    instruction: &'static Effect,
) -> Result<(), Stop> {
    static ABILITY: Ability = Ability::spell();
    let ability = PendingTrigger {
        of: AbilityRef {
            source: Some(s.object_ref(source)),
            card: card_of(s, t, source),
            controller: s.controller(source).into(),
            ..AbilityRef::default()
        },
        ..PendingTrigger::default()
    };
    let mut resolution = Resolution::of_trigger(&ability, &ABILITY);
    let mut scratch = Scratch::new();
    let mut game = Game::new(s, t, &mut scratch.events);
    Run::new(&mut game, &mut resolution).carry_out(instruction)
}

#[test]
fn doubling_three_hundred_counters_places_three_hundred_more() {
    static DOUBLE: Effect = Effect::DoubleCounters {
        objects: Objects::This,
        kind: CounterKind::Charge,
    };
    let (t, mut small, p) = game();
    let bear = put(&mut small, &t, p, "Test Bear");
    let current = small.current(small.object_ref(bear)).unwrap();
    let _ = small
        .add_counters(current, CounterKind::Charge, 200, false)
        .unwrap();
    let mut large = small.widen();
    assert_eq!(
        resolve(&mut small, &t, bear, &DOUBLE),
        Err(Stop::Full(Full::here()))
    );

    let bear = bear.to().unwrap();
    let current = large.current(large.object_ref(bear)).unwrap();
    let _ = large
        .add_counters(current, CounterKind::Charge, 100, false)
        .unwrap();
    resolve(&mut large, &t, bear, &DOUBLE).unwrap();
    assert_eq!(large.counters_of(bear, CounterKind::Charge), 600);
}

#[test]
fn removing_all_counters_clears_three_hundred_counters_of_one_kind() {
    static REMOVE: Effect = Effect::RemoveAllCounters(Objects::This);
    let (t, mut small, p) = game();
    let bear = put(&mut small, &t, p, "Test Bear");
    let current = small.current(small.object_ref(bear)).unwrap();
    let _ = small
        .add_counters(current, CounterKind::Charge, 200, false)
        .unwrap();
    let mut large = small.widen();
    assert_eq!(
        small.add_counters(current, CounterKind::Charge, 100, false),
        Err(Full::here())
    );
    resolve(&mut small, &t, bear, &REMOVE).unwrap();
    assert_eq!(small.counters_of(bear, CounterKind::Charge), 0);

    let bear = bear.to().unwrap();
    let current = large.current(large.object_ref(bear)).unwrap();
    let _ = large
        .add_counters(current, CounterKind::Charge, 100, false)
        .unwrap();
    resolve(&mut large, &t, bear, &REMOVE).unwrap();
    assert_eq!(large.counters_of(bear, CounterKind::Charge), 0);
}

#[test]
fn gaining_and_losing_three_hundred_life_is_exact_in_large() {
    static AMOUNT: Amount = Amount::Fixed(100);
    static GAIN: Effect = Effect::GainLife {
        player: Players::You,
        amount: Amount::Times(3, &AMOUNT),
    };
    static LOSE: Effect = Effect::LoseLife {
        player: Players::You,
        amount: Amount::Times(3, &AMOUNT),
    };
    let (t, mut small, p) = game();
    let bear = put(&mut small, &t, p, "Test Bear");
    let mut large = small.widen();
    let mut small_for_loss = small;
    assert_eq!(
        resolve(&mut small, &t, bear, &GAIN),
        Err(Stop::Full(Full::here()))
    );
    assert_eq!(
        resolve(&mut small_for_loss, &t, bear, &LOSE),
        Err(Stop::Full(Full::here()))
    );

    let bear = bear.to().unwrap();
    resolve(&mut large, &t, bear, &GAIN).unwrap();
    assert_eq!(large.player(p).life(), 320);
    resolve(&mut large, &t, bear, &LOSE).unwrap();
    assert_eq!(large.player(p).life(), 20);
}

#[test]
fn losing_more_than_i16_max_life_is_exact_in_large() {
    static AMOUNT: Amount = Amount::Fixed(200);
    static LOSE: Effect = Effect::LoseLife {
        player: Players::You,
        amount: Amount::Times(200, &AMOUNT),
    };
    let (t, mut small, p) = game();
    let bear = put(&mut small, &t, p, "Test Bear");
    let mut large = small.widen();
    assert_eq!(
        resolve(&mut small, &t, bear, &LOSE),
        Err(Stop::Full(Full::here()))
    );
    resolve(&mut large, &t, bear.to().unwrap(), &LOSE).unwrap();
    assert_eq!(large.player(p).life(), -39_980);
}

#[test]
fn three_hundred_combat_damage_just_kills_the_first_blocker() {
    let (t, mut small, p) = game();
    let q = small.next_player(p);
    let attacker = put(&mut small, &t, p, "Test Bear");
    let first = put(&mut small, &t, q, "Test Bear");
    let card = card_of(&small, &t, first);
    let second = tokens(&mut small, q, card, 1)[0];
    let mut large = small.widen();

    let bear = small.permanent_at(attacker).unwrap();
    let card = card_of(&small, &t, attacker);
    let pump = Continuous::Layer(bear, LayerChange::ModifyPt(100, 0));
    for _ in 0..2 {
        small.start_effect(card, pump, Duration::EndOfTurn).unwrap();
    }
    assert_eq!(
        layers::refresh(&mut small, &t, &mut Scratch::new().events),
        Err(Full::here())
    );

    for (slot, power, toughness) in [(attacker, 300, 2), (first, 0, 300), (second, 0, 1)] {
        let slot = slot.to().unwrap();
        let permanent = large.permanent_at(slot).unwrap();
        let card = card_of(&large, &t, slot);
        let change = Continuous::Layer(permanent, LayerChange::SetBasePt(power, toughness));
        large
            .start_effect(card, change, Duration::EndOfTurn)
            .unwrap();
    }
    refresh(&mut large, &t);
    let attacker = large.permanent_at(attacker.to().unwrap()).unwrap();
    let first = large.permanent_at(first.to().unwrap()).unwrap();
    let second = large.permanent_at(second.to().unwrap()).unwrap();
    large.declare_attacker(attacker, q);
    for blocker in [first, second] {
        large.declare_blocker(blocker);
        large.block(blocker, attacker).unwrap();
    }
    large.board().set_step(TurnStep::CombatDamage);
    let sink = &mut Scratch::new().events;
    crate::facade::combat::begin_damage(&mut large, &t, sink).unwrap();
    crate::facade::combat::divide(
        &mut large,
        &t,
        sink,
        crate::facade::Opt::Lethal(first.slot()),
    )
    .unwrap();
    crate::facade::combat::divide(&mut large, &t, sink, crate::facade::Opt::Done).unwrap();
    assert_eq!(large.object(first.slot()).damage(), 300);
    assert_eq!(large.object(second.slot()).damage(), 0);
    assert_eq!(large.player(q).life(), 20);
}

#[test]
fn three_hundred_floating_mana_can_pay_two_hundred_eighty() {
    use crate::facade::card::{ManaColor, ManaCost};
    use crate::facade::mana::{self, Paying};

    let (t, mut small, p) = game();
    let color = ManaColor::Blue;
    let _ = small.add_mana(p, None, color, 200).unwrap();
    let mut large = small.widen();
    assert_eq!(small.add_mana(p, None, color, 100), Err(Full::here()));
    let _ = large.add_mana(p, None, color, 100).unwrap();
    let cost = ManaCost::new(250, [0, 30, 0, 0, 0, 0]);
    let scratch = &mut Scratch::new();
    let plans = mana::plans(
        &large,
        &t,
        &mut scratch.events,
        p,
        cost,
        Bitboard::EMPTY,
        true,
        Paying::NOTHING,
    )
    .unwrap();
    let plan = plans.get(0).unwrap();
    let spent = mana::pay(
        &mut large,
        &t,
        &mut scratch.events,
        p,
        cost,
        Bitboard::EMPTY,
        plan,
        Paying::NOTHING,
    )
    .unwrap();
    assert_eq!(spent[color.index()], 280);
    assert_eq!(large.player(p).mana().amounts()[color.index()], 20);
}

#[test]
fn a_wide_generic_cost_combines_floating_and_restricted_mana() {
    use vellum_card::{
        CardDef, Cost, CostPart, Face, ManaColor, ManaCost, ManaRestriction, ManaSet,
    };

    static CREATURES: ManaRestriction = ManaRestriction {
        cast: vellum_card::Filter::Types(Types::CREATURE),
        abilities: None,
        of_chosen_type: false,
        rider: None,
    };
    static SOURCE: CardDef = vellum_card::card(
        "Test Mana Converter",
        &[Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::ARTIFACT)
            .abilities(&[Ability::mana(
                Cost::of(vellum_card::mana("{U}"), &[CostPart::TAP]),
                ManaSet::of(ManaColor::Blue, 2),
            )
            .spent_only(&CREATURES)])],
    );
    static SPELL: CardDef = vellum_card::card(
        "Test Creature",
        &[Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::CREATURE)],
    );
    static CARDS: crate::facade::CardTable = crate::facade::CardTable::new(&[&SOURCE, &SPELL]);

    let deck = &[(1, SOURCE.name), (1, SPELL.name)];
    let t = GameTable::new(
        vellum_kernel::format::Format::CONSTRUCTED,
        &CARDS,
        [deck, deck],
    )
    .unwrap();
    let p = Seat::P0;
    let mut s = State::<Large>::deal(&t, 1, crate::facade::Profile::EXACT).unwrap();
    let source = put(&mut s, &t, p, SOURCE.name);
    let spell = find(&s, &t, p, SPELL.name);
    s.board().place(spell, Zone::Hand).unwrap();
    refresh(&mut s, &t);
    let mut pool = crate::facade::state::ManaPool::default();
    pool[ManaColor::Blue] = u64::from(u16::MAX);
    s.board().set_mana(p, pool);

    // The conversion spends one unrestricted blue mana and produces two restricted blue mana.
    // All 65,536 units pay the creature spell together, but none of the restricted mana can
    // pay an unrelated cost.
    let cost = ManaCost::NONE.map_generic(|_| u32::from(u16::MAX) + 1);
    let paying = crate::facade::mana::Paying::casting(&s, &t, spell, FaceIx::FRONT);
    let funds = crate::facade::mana::Funds::of(&s, &t, p).unwrap();
    assert!(funds.pays_for(&s, &t, cost, Bitboard::EMPTY, paying));
    assert!(!funds.pays_for(&s, &t, cost, Bitboard::single(source), paying));
    assert!(!funds.pays_for(
        &s,
        &t,
        cost,
        Bitboard::EMPTY,
        crate::facade::mana::Paying::NOTHING
    ));
    assert!(!funds.pays_for(&s, &t, cost.map_generic(|n| n + 1), Bitboard::EMPTY, paying));
    let mut sink = crate::facade::replacement::event::Sink::off();
    let plans =
        crate::facade::mana::plans(&s, &t, &mut sink, p, cost, Bitboard::EMPTY, true, paying)
            .unwrap();
    assert!(!plans.is_empty());
}

#[test]
fn a_calculated_amount_can_exceed_i32_max_without_losing_counters() {
    static FIRST: Amount = Amount::Fixed(250);
    static SECOND: Amount = Amount::Times(250, &FIRST);
    static THIRD: Amount = Amount::Times(250, &SECOND);
    static PUT: Effect = Effect::AddCounters {
        objects: Objects::This,
        kind: CounterKind::Charge,
        count: Amount::Times(250, &THIRD),
    };
    let (t, mut small, p) = game();
    let bear = put(&mut small, &t, p, "Test Bear");
    let mut large = small.widen();
    assert_eq!(
        resolve(&mut small, &t, bear, &PUT),
        Err(Stop::Full(Full::here()))
    );
    let bear = bear.to().unwrap();
    resolve(&mut large, &t, bear, &PUT).unwrap();
    assert_eq!(large.counters_of(bear, CounterKind::Charge), 250_u64.pow(4));
}

#[test]
fn three_hundred_token_copies_can_enter_as_one_event_in_large() {
    static HUNDRED: Amount = Amount::Fixed(100);
    static COPY: Effect = Effect::CreateCopies {
        player: Players::You,
        of: Objects::This,
        count: Amount::Times(3, &HUNDRED),
        except: None,
    };
    let (t, mut small, p) = game();
    let source = put(&mut small, &t, p, "Test Bear");
    let mut large = small.widen();
    assert_eq!(
        resolve(&mut small, &t, source, &COPY),
        Err(Stop::Full(Full::here()))
    );
    resolve(&mut large, &t, source.to().unwrap(), &COPY).unwrap();
    assert_eq!(large.battlefield().len(), 2);
    assert_eq!(large.count_objects(large.in_zone(Zone::Battlefield)), 301);
}

#[test]
fn two_cost_increases_charge_two_hundred_eighty_generic_mana() {
    use vellum_card::{CardDef, Face, ManaColor, RuleChange, SpellCost};
    use vellum_kernel::format::Format;

    static INCREASE: RuleChange = RuleChange::spell_costs(
        Players::EachPlayer,
        crate::facade::filter::Filter::Any,
        SpellCost::More(140),
    );
    static TAX: CardDef = CardDef {
        name: "Test Large Tax",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            types: Types::ARTIFACT,
            abilities: &[Ability::rule_change(&INCREASE)],
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static SPELL: CardDef = CardDef {
        name: "Test Free Spell",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            types: Types::INSTANT,
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static CARDS: crate::facade::CardTable = crate::facade::CardTable::new(&[&TAX, &SPELL]);

    let deck = &[(2, TAX.name), (1, SPELL.name)];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let p = Seat::P0;
    let mut small = State::new(&t, 37, crate::facade::Profile::EXACT).unwrap();
    small.board().begin_at(1, p, TurnStep::PrecombatMain);
    let tax = put(&mut small, &t, p, TAX.name);
    let card = card_of(&small, &t, tax);
    tokens(&mut small, p, card, 1);
    let spell = find(&small, &t, p, SPELL.name);
    small.board().place(spell, Zone::Hand).unwrap();
    let color = ManaColor::Blue;
    let _ = small.add_mana(p, None, color, 200).unwrap();
    let mut large = small.widen();
    let _ = large.add_mana(p, None, color, 100).unwrap();

    assert_eq!(
        next(&mut small, &t, &mut Scratch::new(), &mut Replay),
        Step::Over(Outcome::Stalled(StallReason::Capacity))
    );
    let scratch = &mut Scratch::new();
    let Step::Decide(d) = next(&mut large, &t, scratch, &mut Replay) else {
        panic!("the spell should be offered in Large");
    };
    let spell = spell.to().unwrap();
    let choice = (0..u16::try_from(d.len()).unwrap())
        .map(crate::facade::decision::Choice)
        .find(|&c| matches!(d.candidates.option(c), Some(crate::facade::Opt::Cast { slot, .. }) if slot == spell))
        .expect("a cast costing two hundred eighty");
    crate::facade::apply(&mut large, &t, scratch, &mut Replay, choice);
    assert_eq!(large.player(p).mana().amounts()[color.index()], 20);
}

#[test]
fn a_fixed_base_power_above_i8_max_widens_instead_of_clamping() {
    use vellum_card::{Colors, Modification, Words};

    let change = Modification::SetBasePt(&Amount::Fixed(200), &Amount::Fixed(1));
    let chosen = || Colors::NONE;
    let words = &Words::NONE;
    assert_eq!(
        LayerChange::<crate::facade::layout::Small>::resolve(change, Seat::P0, words, chosen),
        Err(Full::here())
    );
    assert_eq!(
        LayerChange::<Large>::resolve(change, Seat::P0, words, chosen),
        Ok(Some(LayerChange::SetBasePt(200, 1)))
    );
}

#[test]
fn toughness_threshold_reads_printed_and_layer_seven_values() {
    use vellum_card::Words;
    use vellum_kernel::filter::{Evaluate, Filter};

    let (t, mut s, p) = game();
    let bear = put(&mut s, &t, p, "Test Bear");
    let card = card_of(&s, &t, bear);
    let perm = s.permanent_at(bear).unwrap();
    let matches = |s: &State, n| Filter::ToughnessAtMost(n).matches(s, &t, bear, p, &Words::NONE);

    refresh(&mut s, &t);
    assert!(matches(&s, 2));
    assert!(!matches(&s, 1));

    for (change, threshold) in [(2, 4), (-3, 1)] {
        s.start_effect(
            card,
            Continuous::Layer(perm, LayerChange::ModifyPt(0, change)),
            Duration::EndOfTurn,
        )
        .unwrap();
        refresh(&mut s, &t);
        assert!(matches(&s, threshold));
        assert!(!matches(&s, threshold - 1));
    }

    s.board().place(bear, Zone::Graveyard).unwrap();
    assert!(matches(&s, 2));
    assert!(!matches(&s, 1));
}
