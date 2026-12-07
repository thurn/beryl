//! Tests for `State<Large>` 64-bit counters, large draw/mill short-circuiting, and outcomes.

use beryl_card::prelude::{
    Ability, Amount, CardDef, CounterKind, Effect, Face, Filter, Objects, Players, Types, Zone,
    card,
};

use super::LAND;
use super::cast::Game;
use crate::facade::Decklist;
use crate::facade::card::{Castings, FaceIx};
use crate::facade::ids::{LargeSlot, Seat};
use crate::facade::state::Zone as StateZone;
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Large, Layout, Opt, Outcome, Profile, Replay,
    Scratch, Step, apply, next,
};
use beryl_kernel::SlotId as _;

static COUNTER_SOURCE: CardDef = card(
    "Test Large Counter Source",
    &[Face::EMPTY.types(Types::CREATURE).power_toughness(1, 1)],
);

static DOUBLE_COUNTERS: CardDef = card(
    "Test Large Double Counters",
    &[Face::EMPTY
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&Effect::DoubleCounters {
            objects: Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
            },
            kind: CounterKind::PlusOne,
        })])],
);

static REMOVE_ALL_COUNTERS: CardDef = card(
    "Test Large Remove All Counters",
    &[Face::EMPTY
        .types(Types::SORCERY)
        .abilities(&[
            Ability::spell().effect(&Effect::RemoveAllCounters(Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
            })),
        ])],
);

static DRAW_COUNTERS: CardDef = card(
    "Test Large Draw Counters",
    &[Face::EMPTY
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&Effect::Draw {
            player: Players::You,
            count: Amount::Counters(
                Objects::All {
                    zone: Zone::Battlefield,
                    filter: Filter::Types(Types::CREATURE),
                },
                CounterKind::PlusOne,
            ),
        })])],
);

static MILL_COUNTERS: CardDef = card(
    "Test Large Mill Counters",
    &[Face::EMPTY
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&Effect::Mill {
            player: Players::You,
            count: Amount::Counters(
                Objects::All {
                    zone: Zone::Battlefield,
                    filter: Filter::Types(Types::CREATURE),
                },
                CounterKind::PlusOne,
            ),
        })])],
);

static TABLE: CardTable = CardTable::new(&[
    &LAND,
    &COUNTER_SOURCE,
    &DOUBLE_COUNTERS,
    &REMOVE_ALL_COUNTERS,
    &DRAW_COUNTERS,
    &MILL_COUNTERS,
]);

static DECK: &Decklist = &[
    (2, COUNTER_SOURCE.name),
    (2, DOUBLE_COUNTERS.name),
    (2, REMOVE_ALL_COUNTERS.name),
    (2, DRAW_COUNTERS.name),
    (2, MILL_COUNTERS.name),
    (50, "Test Land"),
];

fn find_opt<L: Layout>(d: &Decision<L>, opt: Opt<L>) -> Choice {
    let i = (0..d.candidates.len())
        .find(|&i| {
            let c = Choice(u16::try_from(i).expect("choice index fits in u16"));
            d.candidates.option(c) == Some(opt)
        })
        .expect("expected option in decision");
    Choice(u16::try_from(i).expect("choice index fits in u16"))
}

fn cast_and_resolve_large(
    large: &mut crate::facade::State<Large>,
    t: &crate::facade::GameTable,
    me: Seat,
    spell: LargeSlot,
) -> Option<Outcome> {
    let mut x = Scratch::<Large>::new();
    let d = match next(large, t, &mut x, &mut Replay) {
        Step::Decide(d) => d,
        Step::Over(o) => return Some(o),
    };
    assert_eq!(d.player, me);
    assert_eq!(d.kind, DecisionKind::Priority);
    let choice = find_opt(
        &d,
        Opt::Cast {
            slot: spell,
            face: FaceIx::FRONT,
            costs: Castings::NONE,
        },
    );
    apply(large, t, &mut x, &mut Replay, choice);
    loop {
        match next(large, t, &mut x, &mut Replay) {
            Step::Decide(d) => {
                if d.kind == DecisionKind::Priority && d.player == me && large.stack().is_empty() {
                    return None;
                }
                apply(large, t, &mut x, &mut Replay, Choice(0));
            }
            Step::Over(o) => return Some(o),
        }
    }
}

#[test]
fn large_counters_double_and_remove_above_u32_max() {
    let mut g = Game::with(&TABLE, DECK, Profile::EXACT);
    let me = g.me;
    let creature = g.give(me, COUNTER_SOURCE.name, StateZone::Battlefield);
    let doubler = g.give(me, DOUBLE_COUNTERS.name, StateZone::Hand);
    let remover = g.give(me, REMOVE_ALL_COUNTERS.name, StateZone::Hand);
    let mut large = g.s.widen();
    let creature = creature.to().unwrap();
    let doubler = doubler.to().unwrap();
    let remover = remover.to().unwrap();

    let big: u64 = u64::from(u32::MAX) + 100;
    let current = large.current(large.object_ref(creature)).unwrap();
    large
        .add_counters(current, CounterKind::PlusOne, big, false)
        .unwrap();
    assert_eq!(large.counters_of(creature, CounterKind::PlusOne), big);

    assert_eq!(cast_and_resolve_large(&mut large, &g.t, me, doubler), None);
    assert_eq!(large.counters_of(creature, CounterKind::PlusOne), big * 2);

    assert_eq!(cast_and_resolve_large(&mut large, &g.t, me, remover), None);
    assert_eq!(large.counters_of(creature, CounterKind::PlusOne), 0);
}

#[test]
fn large_mill_one_million_clamps_to_library_size() {
    let mut g = Game::with(&TABLE, DECK, Profile::EXACT);
    let me = g.me;
    let creature = g.give(me, COUNTER_SOURCE.name, StateZone::Battlefield);
    let miller = g.give(me, MILL_COUNTERS.name, StateZone::Hand);
    // Keep a land in hand so priority stops right after `miller` resolves instead of
    // fast-forwarding to the next draw step with an empty library.
    let _land = g.give(me, LAND.name, StateZone::Hand);
    let mut large = g.s.widen();
    let creature = creature.to().unwrap();
    let miller = miller.to().unwrap();

    let current = large.current(large.object_ref(creature)).unwrap();
    large
        .add_counters(current, CounterKind::PlusOne, 1_000_000, false)
        .unwrap();

    let initial_library = large.library(me).len();
    assert!(initial_library > 0);
    assert_eq!(cast_and_resolve_large(&mut large, &g.t, me, miller), None);
    assert_eq!(large.library(me).len(), 0);
    // All library cards plus the resolved sorcery are in the graveyard.
    assert_eq!(large.graveyard(me).len(), initial_library + 1);
}

#[test]
fn large_draw_one_million_clamps_to_library_and_triggers_empty_library_sba() {
    let mut g = Game::with(&TABLE, DECK, Profile::EXACT);
    let me = g.me;
    let them = g.them;
    let creature = g.give(me, COUNTER_SOURCE.name, StateZone::Battlefield);
    let drawer = g.give(me, DRAW_COUNTERS.name, StateZone::Hand);
    let mut large = g.s.widen();
    let creature = creature.to().unwrap();
    let drawer = drawer.to().unwrap();

    let current = large.current(large.object_ref(creature)).unwrap();
    large
        .add_counters(current, CounterKind::PlusOne, 1_000_000, false)
        .unwrap();

    let outcome = cast_and_resolve_large(&mut large, &g.t, me, drawer);
    assert_eq!(outcome, Some(Outcome::Win(them)));
    assert_eq!(large.library(me).len(), 0);
}
