//! "One or more" zone triggers count a simultaneous move as one event.

use super::*;
use vellum_kernel::bitboard::Bitboard;
use vellum_kernel::event::Sink;
use vellum_rules::replacement::event::{self, Entry, Reason};

const CREATURE: Filter = Filter::Types(Types::CREATURE);
const DIES: Trigger = Trigger::of(TriggerEvent::Dies, Subject::Another(CREATURE))
    .whose(Players::You)
    .batched();
const LEAVES: Trigger = Trigger::of(TriggerEvent::Leaves, Subject::A(CREATURE)).batched();
const GRAVEYARD: Trigger = Trigger::of(
    TriggerEvent::PutIntoGraveyard { from: None },
    Subject::A(Filter::Types(Types::PERMANENT)),
)
.whose(Players::You)
.batched();

static WATCHER: CardDef = creature_card!(
    "Test Batch Watcher",
    &[
        Ability::triggered(&DIES).effect(&gain_life(you(), 1)),
        Ability::triggered(&LEAVES).effect(&gain_life(you(), 2)),
        Ability::triggered(&GRAVEYARD).effect(&gain_life(you(), 4)),
    ]
);
const ENOUGH_LIFE: Condition =
    Condition::Compare(Amount::Life(you()), Comparison::AtLeast, Amount::Fixed(20));

static CONDITIONAL_WATCHER: CardDef = creature_card!(
    "Test Conditional Watcher",
    &[
        Ability::triggered(&GRAVEYARD)
            .triggers_while(&ENOUGH_LIFE)
            .effect(&gain_life(you(), 1)),
        Ability::triggered(&GRAVEYARD)
            .only_if(&ENOUGH_LIFE)
            .effect(&gain_life(you(), 4)),
    ]
);

static VANILLA: CardDef = creature_card!("Test Millable Creature", &[]);
static ZONE_CARDS: CardTable = CardTable::new(&[
    &LAND,
    &WATCHER,
    &CONDITIONAL_WATCHER,
    &VANILLA,
    &NONCREATURE_SPELL,
    &SOLDIER_TOKEN,
]);
const ZONE_DECK: &Decklist = &[
    (40, "Test Land"),
    (4, "Test Batch Watcher"),
    (4, "Test Conditional Watcher"),
    (4, "Test Millable Creature"),
    (4, "Test Noncreature Spell"),
];

fn zone_game() -> (GameTable, State<Large>, LargeSlot) {
    let t = GameTable::new(Format::CONSTRUCTED, &ZONE_CARDS, [ZONE_DECK, ZONE_DECK]).unwrap();
    let mut s = State::deal(&t, 7, Profile::EXACT).unwrap();
    let watcher = put_card(&t, &mut s, Seat::P0, &WATCHER, Zone::Battlefield);
    (t, s, watcher)
}

#[test]
fn a_board_wipe_fires_each_look_back_listener_once_even_when_its_source_dies() {
    let (t, mut s, watcher) = zone_game();
    let first = put_card(&t, &mut s, Seat::P0, &VANILLA, Zone::Battlefield);
    let second = put_card(&t, &mut s, Seat::P0, &VANILLA, Zone::Battlefield);
    let dying = Bitboard::single(watcher) | Bitboard::single(first) | Bitboard::single(second);
    event::move_batch(
        &mut s,
        &t,
        &mut Sink::off(),
        dying,
        Zone::Graveyard,
        Reason::Destroy,
        Entry::default(),
    )
    .unwrap();

    // The dying watcher sees both other creatures die, and sees all three leave.
    // Its graveyard arrival trigger uses the resulting battlefield.
    assert_eq!(s.triggers().len(), 2);
    assert!(
        s.triggers()
            .iter()
            .all(|trigger| trigger.batch.count() == 1)
    );
    resolve_stack(&t, &mut s);
    assert_eq!(s.player(Seat::P0).life(), 23);
}

#[test]
fn separate_deaths_fire_separate_triggers() {
    let (t, mut s, _) = zone_game();
    for _ in 0..2 {
        let creature = put_card(&t, &mut s, Seat::P0, &VANILLA, Zone::Battlefield);
        event::move_one(
            &mut s,
            &t,
            &mut Sink::off(),
            creature,
            Zone::Graveyard,
            Reason::Destroy,
        )
        .unwrap();
    }
    assert_eq!(s.triggers().len(), 6);
    assert!(
        s.triggers()
            .iter()
            .all(|trigger| trigger.batch.count() == 1)
    );
    resolve_stack(&t, &mut s);
    assert_eq!(s.player(Seat::P0).life(), 34);
}

#[test]
fn opponent_dying_and_own_creature_exiled_each_fire_only_the_leaves_trigger() {
    let (t, mut s, _) = zone_game();
    let theirs = put_card(&t, &mut s, Seat::P1, &VANILLA, Zone::Battlefield);
    let ours = put_card(&t, &mut s, Seat::P0, &VANILLA, Zone::Battlefield);
    for (slot, to) in [(theirs, Zone::Graveyard), (ours, Zone::Exile)] {
        event::move_one(&mut s, &t, &mut Sink::off(), slot, to, Reason::Effect).unwrap();
    }
    assert_eq!(
        s.triggers()
            .iter()
            .map(|trigger| trigger.batch.count())
            .sum::<u64>(),
        2
    );
    resolve_stack(&t, &mut s);
    assert_eq!(s.player(Seat::P0).life(), 24);
}

#[test]
fn milling_three_permanents_or_a_mix_fires_one_graveyard_trigger() {
    for definitions in [vec![&VANILLA; 3], vec![&NONCREATURE_SPELL, &VANILLA]] {
        let (t, mut s, _) = zone_game();
        let mut milled = Bitboard::EMPTY;
        for def in definitions {
            let slot = put_card(&t, &mut s, Seat::P0, def, Zone::Hand);
            milled.insert(slot);
            s.move_object(
                &mut Sink::off(),
                slot,
                Zone::Library,
                vellum_kernel::zone::Place::Top,
            )
            .unwrap();
        }
        event::move_batch(
            &mut s,
            &t,
            &mut Sink::off(),
            milled,
            Zone::Graveyard,
            Reason::Mill,
            Entry::default(),
        )
        .unwrap();
        assert_eq!(s.triggers().len(), 1);
        assert_eq!(s.triggers()[0].batch.count(), 1);
        resolve_stack(&t, &mut s);
        assert_eq!(s.player(Seat::P0).life(), 24);
    }
}

#[test]
fn dying_tokens_are_creatures_but_not_permanent_cards() {
    let (t, mut s, _) = zone_game();
    create_tokens_via_rules(&t, &mut s, Seat::P0, &SOLDIER_TOKEN, 3);
    let token = s
        .battlefield()
        .iter()
        .copied()
        .find(|&slot| s.object(slot).is_token())
        .unwrap();
    event::move_one(
        &mut s,
        &t,
        &mut Sink::off(),
        token,
        Zone::Graveyard,
        Reason::Destroy,
    )
    .unwrap();
    assert_eq!(s.triggers().len(), 2);
    assert!(
        s.triggers()
            .iter()
            .all(|trigger| trigger.batch.count() == 1)
    );
    resolve_stack(&t, &mut s);
    assert_eq!(s.player(Seat::P0).life(), 23);
}

#[test]
fn a_while_condition_is_checked_when_the_event_happens() {
    let t = GameTable::new(Format::CONSTRUCTED, &ZONE_CARDS, [ZONE_DECK, ZONE_DECK]).unwrap();
    let mut s = State::deal(&t, 7, Profile::EXACT).unwrap();
    put_card(
        &t,
        &mut s,
        Seat::P0,
        &CONDITIONAL_WATCHER,
        Zone::Battlefield,
    );
    let creature = put_card(&t, &mut s, Seat::P0, &VANILLA, Zone::Battlefield);
    event::move_one(
        &mut s,
        &t,
        &mut Sink::off(),
        creature,
        Zone::Graveyard,
        Reason::Destroy,
    )
    .unwrap();
    assert_eq!(s.triggers().len(), 2);

    // Neither condition holds at resolution. Only the intervening "if" asks again.
    let _ = s.lose_life(Seat::P0, 2).unwrap();
    resolve_stack(&t, &mut s);
    assert_eq!(s.player(Seat::P0).life(), 19);
}
