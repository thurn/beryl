//! Tests for `State<Large>` 64-bit counters, large draw/mill short-circuiting, and outcomes.

use vellum_card::prelude::{
    Ability, Amount, CardDef, Cost, CounterKind, Effect, Face, Filter, ManaChange, ManaColor,
    ManaCost, ManaSet, Objects, Players, Replacement, Term, Types, Zone, card,
};
use vellum_kernel::event::Event;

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
use vellum_kernel::SlotId as _;

static COUNTER_SOURCE: CardDef = card(
    "Test Large Counter Source",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)],
);

static DOUBLE_COUNTERS: CardDef = card(
    "Test Large Double Counters",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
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
        .cost(vellum_card::ManaCost::NONE)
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
        .cost(vellum_card::ManaCost::NONE)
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
        .cost(vellum_card::ManaCost::NONE)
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

static COUNTER_MANA_AMOUNT: Amount = Amount::Counters(
    Objects::All {
        zone: Zone::Battlefield,
        filter: Filter::Types(Types::CREATURE),
    },
    CounterKind::PlusOne,
);

static BIG_MANA_TERMS: [Term; 1] = [Term::counted(ManaColor::Green, COUNTER_MANA_AMOUNT)];

/// A land whose mana ability adds {G} for each +1/+1 counter on creatures (like Gaea's Cradle).
static BIG_MANA_LAND: CardDef = card(
    "Test Large Mana Land",
    &[Face::EMPTY
        .types(Types::LAND)
        .abilities(&[Ability::mana_of(Cost::TAP, &BIG_MANA_TERMS)])],
);

static TRIPLE_MANA_CHANGE: ManaChange = ManaChange::Multiplies {
    tapped: Filter::Any,
    by: 3,
};

/// An enchantment that triples mana produced by tapped permanents (like Nyxbloom Ancient).
static TRIPLE_MANA: CardDef = card(
    "Test Large Triple Mana",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::mana_change(&TRIPLE_MANA_CHANGE)])],
);

static BIG_MANA_RITUAL: CardDef = card(
    "Test Large Mana Ritual",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&Effect::AddManaOfKind {
            player: Players::You,
            kind: ManaColor::Green,
            amount: COUNTER_MANA_AMOUNT,
        })])],
);

static X_AMOUNT: Amount = Amount::X;

/// An artifact costing {X}{R}{G}: enters with X charge counters.
static X_RG_ARTIFACT: CardDef = card(
    "Test Large X RG Artifact",
    &[Face::EMPTY
        .cost(vellum_card::mana("{X}{R}{G}"))
        .types(Types::ARTIFACT)
        .abilities(&[Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::Charge,
            &X_AMOUNT,
        ))])],
);

/// An artifact costing {X}: enters with X charge counters.
static X_ARTIFACT: CardDef = card(
    "Test Large X Artifact",
    &[Face::EMPTY
        .cost(ManaCost::X)
        .types(Types::ARTIFACT)
        .abilities(&[Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::Charge,
            &X_AMOUNT,
        ))])],
);

static RED_LAND: CardDef = card(
    "Test Large Red Land",
    &[Face::EMPTY
        .types(Types::LAND)
        .abilities(&[Ability::tap_for_mana(ManaSet::one(ManaColor::Red))])],
);

static GREEN_LAND: CardDef = card(
    "Test Large Green Land",
    &[Face::EMPTY
        .types(Types::LAND)
        .abilities(&[Ability::tap_for_mana(ManaSet::one(ManaColor::Green))])],
);

static TABLE: CardTable = CardTable::new(&[
    &LAND,
    &COUNTER_SOURCE,
    &DOUBLE_COUNTERS,
    &REMOVE_ALL_COUNTERS,
    &DRAW_COUNTERS,
    &MILL_COUNTERS,
    &BIG_MANA_LAND,
    &TRIPLE_MANA,
    &BIG_MANA_RITUAL,
    &X_RG_ARTIFACT,
    &X_ARTIFACT,
    &RED_LAND,
    &GREEN_LAND,
]);

static DECK: &Decklist = &[
    (2, COUNTER_SOURCE.name),
    (2, DOUBLE_COUNTERS.name),
    (2, REMOVE_ALL_COUNTERS.name),
    (2, DRAW_COUNTERS.name),
    (2, MILL_COUNTERS.name),
    (2, BIG_MANA_LAND.name),
    (2, TRIPLE_MANA.name),
    (2, BIG_MANA_RITUAL.name),
    (2, X_RG_ARTIFACT.name),
    (2, X_ARTIFACT.name),
    (2, RED_LAND.name),
    (2, GREEN_LAND.name),
    (36, "Test Land"),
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

fn mana_events(x: &Scratch<Large>) -> Vec<(ManaColor, u64)> {
    x.events
        .events()
        .iter()
        .filter_map(|e| match *e {
            Event::Mana { color, amount, .. } => Some((color, amount)),
            _ => None,
        })
        .collect()
}

#[test]
fn large_mana_production_with_multiplier_emits_single_event_in_o1() {
    let mut g = Game::with(&TABLE, DECK, Profile::EXACT);
    let me = g.me;
    g.s.set_profile(Profile {
        taps_mana: Some(me),
        ..Profile::EXACT
    });
    let creature = g.give(me, COUNTER_SOURCE.name, StateZone::Battlefield);
    let mana_land = g.give(me, BIG_MANA_LAND.name, StateZone::Battlefield);
    let _tripler = g.give(me, TRIPLE_MANA.name, StateZone::Battlefield);
    let ritual = g.give(me, BIG_MANA_RITUAL.name, StateZone::Hand);
    let _land = g.give(me, LAND.name, StateZone::Hand);
    let mut large = g.s.widen();
    let creature: LargeSlot = creature.to().unwrap();
    let mana_land: LargeSlot = mana_land.to().unwrap();
    let ritual: LargeSlot = ritual.to().unwrap();

    let current = large.current(large.object_ref(creature)).unwrap();
    large
        .add_counters(current, CounterKind::PlusOne, 1_000_000, false)
        .unwrap();

    // Activate the counted mana land at priority with a 3x mana multiplier.
    let mut x = Scratch::<Large>::recording();
    let Step::Decide(d) = next(&mut large, &g.t, &mut x, &mut Replay) else {
        panic!("expected priority decision");
    };
    assert_eq!(d.kind, DecisionKind::Priority);
    let activate_choice = (0..d.candidates.len())
        .find(|&i| {
            matches!(
                d.candidates.option(Choice(i as u16)),
                Some(Opt::Activate { slot, .. } | Opt::Mana { slot, .. }) if slot == mana_land
            )
        })
        .expect("expected standalone activation of counted mana land");
    apply(
        &mut large,
        &g.t,
        &mut x,
        &mut Replay,
        Choice(activate_choice as u16),
    );
    assert_eq!(
        large.player(me).mana().amounts()[ManaColor::Green.index()],
        3_000_000
    );
    assert_eq!(mana_events(&x), vec![(ManaColor::Green, 3_000_000)]);

    // Also verify `Effect::AddManaOfKind` adds 1,000,000 in a single Event::Mana.
    x = Scratch::<Large>::recording();
    let Step::Decide(d) = next(&mut large, &g.t, &mut x, &mut Replay) else {
        panic!("expected priority decision");
    };
    let cast_choice = find_opt(
        &d,
        Opt::Cast {
            slot: ritual,
            face: FaceIx::FRONT,
            costs: Castings::NONE,
        },
    );
    apply(&mut large, &g.t, &mut x, &mut Replay, cast_choice);
    loop {
        match next(&mut large, &g.t, &mut x, &mut Replay) {
            Step::Decide(d) => {
                if d.kind == DecisionKind::Priority && d.player == me && large.stack().is_empty() {
                    break;
                }
                apply(&mut large, &g.t, &mut x, &mut Replay, Choice(0));
            }
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }
    assert_eq!(
        large.player(me).mana().amounts()[ManaColor::Green.index()],
        4_000_000
    );
    assert_eq!(mana_events(&x), vec![(ManaColor::Green, 1_000_000)]);
}

#[test]
fn large_rich_mana_source_with_multiplier_pays_three_million_x_spell_in_o1() {
    let mut g = Game::with(&TABLE, DECK, Profile::EXACT);
    let me = g.me;
    let creature = g.give(me, COUNTER_SOURCE.name, StateZone::Battlefield);
    let _mana_land = g.give(me, BIG_MANA_LAND.name, StateZone::Battlefield);
    let _tripler = g.give(me, TRIPLE_MANA.name, StateZone::Battlefield);
    let spell = g.give(me, X_ARTIFACT.name, StateZone::Hand);
    let _land = g.give(me, LAND.name, StateZone::Hand);
    let mut large = g.s.widen();
    let creature: LargeSlot = creature.to().unwrap();
    let spell: LargeSlot = spell.to().unwrap();

    let current = large.current(large.object_ref(creature)).unwrap();
    large
        .add_counters(current, CounterKind::PlusOne, 1_000_000, false)
        .unwrap();

    let mut x = Scratch::<Large>::recording();
    let Step::Decide(d) = next(&mut large, &g.t, &mut x, &mut Replay) else {
        panic!("expected priority");
    };
    let cast = find_opt(
        &d,
        Opt::Cast {
            slot: spell,
            face: FaceIx::FRONT,
            costs: Castings::NONE,
        },
    );
    apply(&mut large, &g.t, &mut x, &mut Replay, cast);

    let Step::Decide(d) = next(&mut large, &g.t, &mut x, &mut Replay) else {
        panic!("expected X decision");
    };
    assert_eq!(d.kind, DecisionKind::X);
    assert!(d.candidates.len() <= 64);
    let pick_x = find_opt(&d, Opt::Number(3_000_000));
    apply(&mut large, &g.t, &mut x, &mut Replay, pick_x);

    loop {
        match next(&mut large, &g.t, &mut x, &mut Replay) {
            Step::Decide(d) => {
                if d.kind == DecisionKind::Priority && d.player == me && large.stack().is_empty() {
                    break;
                }
                apply(&mut large, &g.t, &mut x, &mut Replay, Choice(0));
            }
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }
    assert_eq!(large.counters_of(spell, CounterKind::Charge), 3_000_000);
    assert_eq!(mana_events(&x), vec![(ManaColor::Green, 3_000_000)]);
}

#[test]
fn large_multicolor_pool_pays_mixed_color_and_generic_in_o_colors() {
    let mut g = Game::with(&TABLE, DECK, Profile::EXACT);
    let me = g.me;
    let spell = g.give(me, X_RG_ARTIFACT.name, StateZone::Hand);
    let _land = g.give(me, LAND.name, StateZone::Hand);
    let mut large = g.s.widen();
    let spell: LargeSlot = spell.to().unwrap();

    // Put 1,000,000 of every single mana type in the pool (6,000,000 total).
    for color in ManaColor::ALL {
        large.add_mana(me, None, color, 1_000_000).unwrap();
    }

    let mut x = Scratch::<Large>::new();
    let Step::Decide(d) = next(&mut large, &g.t, &mut x, &mut Replay) else {
        panic!("expected priority");
    };
    let cast = find_opt(
        &d,
        Opt::Cast {
            slot: spell,
            face: FaceIx::FRONT,
            costs: Castings::NONE,
        },
    );
    apply(&mut large, &g.t, &mut x, &mut Replay, cast);

    let Step::Decide(d) = next(&mut large, &g.t, &mut x, &mut Replay) else {
        panic!("expected X decision");
    };
    assert_eq!(d.kind, DecisionKind::X);
    assert!(d.candidates.len() <= 64);
    let max_x = 5_999_998u64;
    let pick_x = find_opt(&d, Opt::Number(max_x));
    apply(&mut large, &g.t, &mut x, &mut Replay, pick_x);

    loop {
        match next(&mut large, &g.t, &mut x, &mut Replay) {
            Step::Decide(d) => {
                if d.kind == DecisionKind::Priority && d.player == me && large.stack().is_empty() {
                    break;
                }
                apply(&mut large, &g.t, &mut x, &mut Replay, Choice(0));
            }
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }
    assert_eq!(large.player(me).mana().amounts(), [0; 6]);
    assert_eq!(large.counters_of(spell, CounterKind::Charge), max_x);
}

#[test]
fn large_multicolor_pool_plus_lands_pays_missing_colors_in_o_colors() {
    let mut g = Game::with(&TABLE, DECK, Profile::EXACT);
    let me = g.me;
    let spell = g.give(me, X_RG_ARTIFACT.name, StateZone::Hand);
    let _red = g.give(me, RED_LAND.name, StateZone::Battlefield);
    let _green = g.give(me, GREEN_LAND.name, StateZone::Battlefield);
    let _land = g.give(me, LAND.name, StateZone::Hand);
    let mut large = g.s.widen();
    let spell: LargeSlot = spell.to().unwrap();

    // Floating pool holds only W and U (1,000,000 each); {R}{G} must come from lands.
    large
        .add_mana(me, None, ManaColor::White, 1_000_000)
        .unwrap();
    large
        .add_mana(me, None, ManaColor::Blue, 1_000_000)
        .unwrap();

    let mut x = Scratch::<Large>::new();
    let Step::Decide(d) = next(&mut large, &g.t, &mut x, &mut Replay) else {
        panic!("expected priority");
    };
    let cast = find_opt(
        &d,
        Opt::Cast {
            slot: spell,
            face: FaceIx::FRONT,
            costs: Castings::NONE,
        },
    );
    apply(&mut large, &g.t, &mut x, &mut Replay, cast);

    let Step::Decide(d) = next(&mut large, &g.t, &mut x, &mut Replay) else {
        panic!("expected X decision");
    };
    assert_eq!(d.kind, DecisionKind::X);
    assert!(d.candidates.len() <= 64);
    let pick_x = find_opt(&d, Opt::Number(1_000_000));
    apply(&mut large, &g.t, &mut x, &mut Replay, pick_x);

    loop {
        match next(&mut large, &g.t, &mut x, &mut Replay) {
            Step::Decide(d) => {
                if d.kind == DecisionKind::Priority && d.player == me && large.stack().is_empty() {
                    break;
                }
                apply(&mut large, &g.t, &mut x, &mut Replay, Choice(0));
            }
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }
    assert_eq!(large.counters_of(spell, CounterKind::Charge), 1_000_000);
    assert_eq!(
        large.player(me).mana().amounts(),
        [0, 1_000_000, 0, 0, 0, 0]
    );
}

#[test]
fn large_x_spell_with_one_million_mana_offers_compact_choices_and_resolves() {
    let mut g = Game::with(&TABLE, DECK, Profile::EXACT);
    let me = g.me;
    let spell = g.give(me, X_ARTIFACT.name, StateZone::Hand);
    let _land = g.give(me, LAND.name, StateZone::Hand);
    let mut large = g.s.widen();
    let spell: LargeSlot = spell.to().unwrap();

    large
        .add_mana(me, None, ManaColor::Green, 1_000_000)
        .unwrap();

    let mut x = Scratch::<Large>::new();
    let Step::Decide(d) = next(&mut large, &g.t, &mut x, &mut Replay) else {
        panic!("expected priority");
    };
    let cast = find_opt(
        &d,
        Opt::Cast {
            slot: spell,
            face: FaceIx::FRONT,
            costs: Castings::NONE,
        },
    );
    apply(&mut large, &g.t, &mut x, &mut Replay, cast);

    let Step::Decide(d) = next(&mut large, &g.t, &mut x, &mut Replay) else {
        panic!("expected X decision");
    };
    assert_eq!(d.kind, DecisionKind::X);
    assert!(
        d.candidates.len() <= 64,
        "expected <= 64 canonical X options, got {}",
        d.candidates.len()
    );
    for expected in [
        0u64, 1, 32, 64, 100, 1_000, 10_000, 100_000, 500_000, 1_000_000,
    ] {
        let _ = find_opt(&d, Opt::Number(expected));
    }
    let pick_million = find_opt(&d, Opt::Number(1_000_000));
    apply(&mut large, &g.t, &mut x, &mut Replay, pick_million);

    loop {
        match next(&mut large, &g.t, &mut x, &mut Replay) {
            Step::Decide(d) => {
                if d.kind == DecisionKind::Priority && d.player == me && large.stack().is_empty() {
                    break;
                }
                apply(&mut large, &g.t, &mut x, &mut Replay, Choice(0));
            }
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }
    assert_eq!(large.counters_of(spell, CounterKind::Charge), 1_000_000);
    assert_eq!(
        large.player(me).mana().amounts()[ManaColor::Green.index()],
        0
    );
}
