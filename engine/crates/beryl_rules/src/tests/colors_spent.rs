//! The colors of mana spent to cast a spell, which converge reads (`Amount::ColorsSpent`):
//! recorded by every way of paying, offered as separate payment plans, and zero for a copy.

use beryl_card::{
    Ability, Amount, CardDef, Effect, Face, ManaColor, ManaSet, Objects, Players, SpecIx,
    TargetSpec, Types, definition::Shape,
};

use super::cast::{Game, ISLAND, cast};
use super::{DUAL, LAND};
use crate::card::FaceIx;
use crate::ids::Slot;
use crate::mana::{self, Paying};
use crate::replacement::event::Sink;
use crate::state::Zone;
use crate::{Bitboard, CardTable, DecisionKind, Opt, Payment, Profile};

/// "You gain life equal to the number of colors of mana spent to cast this spell."
static CONVERGE: CardDef = CardDef {
    name: "Test Converging Gift",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        cost: beryl_card::mana("{1}{W}"),
        abilities: &[Ability::spell().effect(&Effect::GainLife {
            player: Players::You,
            amount: Amount::ColorsSpent,
        })],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// The same cost and a fixed amount: "You gain 1 life."
static PLAIN: CardDef = CardDef {
    name: "Test Plain Gift",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        cost: beryl_card::mana("{1}{W}"),
        abilities: &[Ability::spell().effect(&Effect::GainLife {
            player: Players::You,
            amount: Amount::Fixed(1),
        })],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// {X}{W}: "You gain life equal to the number of colors of mana spent to cast this spell."
static CONVERGE_X: CardDef = CardDef {
    name: "Test Converging X",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        cost: beryl_card::mana("{X}{W}"),
        abilities: CONVERGE.faces[0].abilities,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Copy target spell." For free.
static COPY: CardDef = CardDef {
    name: "Test Free Copy",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&Effect::CopySpell {
                spells: Objects::Target(SpecIx::new(0)),
                count: Amount::Fixed(1),
                except: None,
                new_targets: false,
            })],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "{T}: Add {C}."
static WASTES: CardDef = CardDef {
    name: "Test Colorless Land",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// {6}{W}: "You gain life equal to the number of colors of mana spent to cast this spell."
static CONVERGE_SEVEN: CardDef = CardDef {
    name: "Test Converging Seven",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        cost: beryl_card::mana("{6}{W}"),
        abilities: CONVERGE.faces[0].abilities,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "{T}: Add {W} or {B}."
static WB_LAND: CardDef = CardDef {
    name: "Test WB Land",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[
            Ability::tap_for_mana(ManaSet::one(ManaColor::White)),
            Ability::tap_for_mana(ManaSet::one(ManaColor::Black)),
        ],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "{T}: Add {W}, {U}, {R}, or {G}."
static WURG_LAND: CardDef = CardDef {
    name: "Test WURG Land",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[
            Ability::tap_for_mana(ManaSet::one(ManaColor::White)),
            Ability::tap_for_mana(ManaSet::one(ManaColor::Blue)),
            Ability::tap_for_mana(ManaSet::one(ManaColor::Red)),
            Ability::tap_for_mana(ManaSet::one(ManaColor::Green)),
        ],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "{T}: Add one mana of any color."
static ANY_COLOR_LAND: CardDef = CardDef {
    name: "Test Any Color Land",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::tap_for_mana(ManaSet::any_color(1))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[
    &CONVERGE,
    &CONVERGE_X,
    &CONVERGE_SEVEN,
    &PLAIN,
    &COPY,
    &LAND,
    &ISLAND,
    &DUAL,
    &WASTES,
    &WB_LAND,
    &WURG_LAND,
    &ANY_COLOR_LAND,
]);
static WITHOUT: CardTable = CardTable::new(&[&PLAIN, &COPY, &LAND, &ISLAND, &DUAL, &WASTES]);

const DECK: &[(u8, &str)] = &[
    (4, "Test Converging Gift"),
    (2, "Test Converging X"),
    (4, "Test Plain Gift"),
    (4, "Test Free Copy"),
    (8, "Test Land"),
    (8, "Test Island"),
    (5, "Test Dual"),
    (5, "Test Colorless Land"),
];
const DECK_WITHOUT: &[(u8, &str)] = &[
    (8, "Test Plain Gift"),
    (4, "Test Free Copy"),
    (8, "Test Land"),
    (8, "Test Island"),
    (6, "Test Dual"),
    (6, "Test Colorless Land"),
];

const DECK_MANY: &[(u8, &str)] = &[
    (10, "Test Converging Seven"),
    (10, "Test WB Land"),
    (14, "Test WURG Land"),
    (14, "Test Any Color Land"),
];

fn game(payment: Payment) -> Game {
    Game::with(
        &CARDS,
        DECK,
        Profile {
            payment,
            ..Profile::EXACT
        },
    )
}

fn life(g: &Game) -> i64 {
    beryl_kernel::Number::to_i64(g.s.player(g.me).life())
}

/// Gives the starting player `lands` on the battlefield and `spell` in hand.
fn board(g: &mut Game, lands: &[&CardDef], spell: &CardDef) -> Slot {
    for land in lands {
        g.give(g.me, land.name, Zone::Battlefield);
    }
    g.give(g.me, spell.name, Zone::Hand)
}

/// The life the converge spell gains, cast with Auto Pay from `lands`: the one plan they offer,
/// or the first of several.
fn gained_with(lands: &[&CardDef]) -> i64 {
    let mut g = game(Payment::KeepMostPayable);
    let spell = board(&mut g, lands, &CONVERGE);
    let before = life(&g);
    g.pick(cast(spell));
    if g.current().kind == DecisionKind::PaymentPlan {
        g.pick(Opt::Plan(0));
    }
    g.pass_both();
    life(&g) - before
}

#[test]
fn a_spell_paid_with_white_and_blue_reads_two_and_with_two_white_one() {
    assert_eq!(gained_with(&[&LAND, &ISLAND]), 2);
    assert_eq!(gained_with(&[&LAND, &LAND]), 1);
}

#[test]
fn colorless_mana_adds_no_color() {
    assert_eq!(gained_with(&[&LAND, &WASTES]), 1);
}

#[test]
fn a_copy_of_the_spell_was_not_cast_and_reads_zero() {
    let mut g = game(Payment::KeepMostPayable);
    let spell = board(&mut g, &[&LAND, &ISLAND], &CONVERGE);
    let copy = g.give(g.me, COPY.name, Zone::Hand);
    let before = life(&g);
    g.pick(cast(spell));
    // The converge spell is the copy's one legal target, which the game takes.
    g.pick(cast(copy));
    // The copy spell resolves, then the copy it made, then the spell.
    g.pass_both();
    g.pass_both();
    assert_eq!(life(&g), before, "the copy gains nothing");
    g.pass_both();
    assert_eq!(life(&g), before + 2);
}

#[test]
fn a_manual_payment_records_the_colors_of_each_mana_spent() {
    let mut g = game(Payment::Manual);
    let spell = board(&mut g, &[&LAND, &ISLAND], &CONVERGE);
    let island =
        g.s.battlefield()
            .iter()
            .copied()
            .find(|&slot| g.s.definition_name(&g.t, slot) == ISLAND.name);
    let before = life(&g);
    g.pick(cast(spell));
    assert_eq!(g.current().kind, DecisionKind::ManaPayment);
    g.pick(Opt::Mana {
        slot: island.unwrap(),
        color: ManaColor::Blue,
    });
    if g.current().kind == DecisionKind::ManaPayment {
        g.pick(Opt::Pool(ManaColor::White));
    }
    g.pass_both();
    assert_eq!(life(&g), before + 2);
}

/// A dual land and a Plains pay {1}{W} with white alone or with white and blue: one plan for
/// each, the more colors first.
#[test]
fn the_plans_for_a_spell_that_reads_colors_differ_by_the_colors_spent() {
    for (choice, gained) in [(0, 2), (1, 1)] {
        let mut g = game(Payment::KeepMostPayable);
        let spell = board(&mut g, &[&LAND, &DUAL], &CONVERGE);
        let before = life(&g);
        g.pick(cast(spell));
        let d = g.current();
        assert_eq!(d.kind, DecisionKind::PaymentPlan);
        assert_eq!(d.len(), 2);
        g.pick(Opt::Plan(choice));
        g.pass_both();
        assert_eq!(life(&g) - before, gained);
    }
}

/// The plans for a spell that doesn't read the colors spent, on one board in a game with a
/// converge card and in one without: the same list.
#[test]
fn the_plans_for_any_other_spell_are_as_in_a_game_without_converge() {
    let plans = |cards: &'static CardTable, deck: &'static [(u8, &'static str)]| {
        let mut g = Game::with(cards, deck, Profile::EXACT);
        let spell = board(&mut g, &[&LAND, &DUAL, &ISLAND, &WASTES, &DUAL], &PLAIN);
        // Settles the board's derived state, as a priority decision does.
        g.current();
        let paying = Paying::casting(&g.s, &g.t, spell, FaceIx::FRONT);
        let cost = PLAIN.faces[0].cost;
        let mut sink = Sink::off();
        let found = mana::plans(
            &g.s,
            &g.t,
            &mut sink,
            g.me,
            cost,
            Bitboard::EMPTY,
            false,
            paying,
        )
        .unwrap();
        found.iter().map(|p| (*p).clone()).collect::<Vec<_>>()
    };
    let with = plans(&CARDS, DECK);
    assert!(!with.is_empty());
    assert_eq!(with, plans(&WITHOUT, DECK_WITHOUT));
}

/// X is chosen before the mana is paid, so a rollout sets the X of {X}{W} to the colors the
/// player's sources could add beyond white: blue from an Island and a dual land, and nothing
/// from a colorless land.
#[test]
fn the_x_worth_choosing_counts_the_colors_beyond_those_the_cost_requires() {
    let mut g = game(Payment::KeepMostPayable);
    let spell = board(&mut g, &[&LAND, &ISLAND, &DUAL, &WASTES], &CONVERGE_X);
    assert_eq!(
        crate::converge_x(&g.s, &g.t, g.me),
        None,
        "nothing is being cast"
    );
    g.pick(cast(spell));
    assert_eq!(g.current().kind, DecisionKind::X);
    assert_eq!(crate::converge_x(&g.s, &g.t, g.me), Some(1));
}

/// One source that makes W or B followed by six sources that each make W, U, R or G has 4^6
/// leaves under unit-by-unit search with unit 0 as W, so a fixed leaf cutoff misses B and
/// WUBRG. The grouped memoized search offers the five-color plan and spends all five colors.
#[test]
fn five_color_plan_is_offered_with_many_multicolor_sources() {
    const WB: u8 = (1 << 0) | (1 << 2);
    const WURG: u8 = (1 << 0) | (1 << 1) | (1 << 3) | (1 << 4);
    const WUBRG: u8 = (1 << 5) - 1;

    let cost = CONVERGE_SEVEN.faces[0].cost;
    let units = [
        (WB, 1),
        (WURG, 1),
        (WURG, 1),
        (WURG, 1),
        (WURG, 1),
        (WURG, 1),
        (WURG, 1),
    ];
    let (choices, _) = mana::color_choices_with_stats(cost, &units);
    assert_ne!(choices & (1 << WUBRG), 0, "WUBRG must be offered");
    let picks = mana::color_assign(cost, &units, WUBRG).expect("WUBRG must be assignable");
    assert_eq!(picks.len(), units.len());
    let mut amounts = [0_u32; 6];
    let mut mask = 0_u8;
    for (&(allowed, n), &kind) in units.iter().zip(picks.iter()) {
        assert_ne!(allowed & (1 << kind), 0);
        amounts[kind] += n;
        if kind < 5 {
            mask |= 1 << kind;
        }
    }
    assert_eq!(mask, WUBRG);
    assert!(mana::amounts_pay(amounts, cost));

    let mut g = Game::with(
        &CARDS,
        DECK_MANY,
        Profile {
            payment: Payment::KeepMostPayable,
            ..Profile::EXACT
        },
    );
    let spell = board(
        &mut g,
        &[
            &WB_LAND, &WURG_LAND, &WURG_LAND, &WURG_LAND, &WURG_LAND, &WURG_LAND, &WURG_LAND,
        ],
        &CONVERGE_SEVEN,
    );
    let before = life(&g);
    g.pick(cast(spell));
    assert_eq!(g.current().kind, DecisionKind::PaymentPlan);
    // Plans are ordered with more colors first, so plan 0 spends all five colors.
    g.pick(Opt::Plan(0));
    g.pass_both();
    assert_eq!(life(&g) - before, 5);
}

/// Seven sources that each make any color reach every non-empty color mask compatible with the
/// cost, and grouping identical units keeps the search bounded by multiset splits (C(11, 4) =
/// 330 leaves and 1 memo entry) instead of 5^7 = 78,125 unit-by-unit leaves.
#[test]
fn seven_any_color_sources_list_every_reachable_mask_in_few_steps() {
    const ALL_FIVE: u8 = (1 << 5) - 1;
    let units = [(ALL_FIVE, 1); 7];

    // Cost {6}{W}: every 5-bit mask containing W (bit 0) is reachable (16 masks).
    let cost_w = CONVERGE_SEVEN.faces[0].cost;
    let expected_w: u32 = (1_u8..32)
        .filter(|m| m & 1 != 0)
        .fold(0, |acc, m| acc | (1 << m));
    let (choices_w, stats_w) = mana::color_choices_with_stats(cost_w, &units);
    assert_eq!(choices_w, expected_w);
    assert_eq!(stats_w.memo_entries, 1);
    assert_eq!(stats_w.leaves, 330);

    // Cost {7}: every non-empty 5-bit mask is reachable (31 masks).
    let cost_generic = beryl_card::mana("{7}");
    let expected_generic: u32 = u32::MAX ^ 1;
    let (choices_generic, stats_generic) = mana::color_choices_with_stats(cost_generic, &units);
    assert_eq!(choices_generic, expected_generic);
    assert_eq!(stats_generic.memo_entries, 1);
    assert_eq!(stats_generic.leaves, 330);

    for mask in 1_u8..32 {
        let picks = mana::color_assign(cost_generic, &units, mask)
            .expect("every non-empty mask must be assignable");
        assert_eq!(picks.len(), 7);
        let mut amounts = [0_u32; 6];
        let mut got_mask = 0_u8;
        for &kind in &picks {
            assert!(kind < 5);
            amounts[kind] += 1;
            got_mask |= 1 << kind;
        }
        assert_eq!(got_mask, mask);
        assert!(mana::amounts_pay(amounts, cost_generic));
    }

    let mut g = Game::with(
        &CARDS,
        DECK_MANY,
        Profile {
            payment: Payment::KeepMostPayable,
            ..Profile::EXACT
        },
    );
    let spell = board(
        &mut g,
        &[
            &ANY_COLOR_LAND,
            &ANY_COLOR_LAND,
            &ANY_COLOR_LAND,
            &ANY_COLOR_LAND,
            &ANY_COLOR_LAND,
            &ANY_COLOR_LAND,
            &ANY_COLOR_LAND,
        ],
        &CONVERGE_SEVEN,
    );
    let before = life(&g);
    g.pick(cast(spell));
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::PaymentPlan);
    assert_eq!(d.len(), 16, "all 16 masks containing white must be offered");
    g.pick(Opt::Plan(0));
    g.pass_both();
    assert_eq!(life(&g) - before, 5);
}
