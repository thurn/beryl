//! Mana abilities that do more than add mana, as "{T}: Add {C}{C}. This land deals 2 damage to
//! you." does: what tapping the source does, and how the mana solver weighs the damage.

use vellum_card::effect::build::{add_mana, deal_damage_to, sequence, you};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::bitboard::Bitboard;
use crate::facade::card::{
    Ability, CardDef, Cost, Effect, Face, ManaColor, ManaCost, ManaSet, Recipients, Types,
};
use crate::facade::ids::Slot;
use crate::facade::mana::{self, Paying};
use crate::facade::replacement::event::Sink;
use crate::facade::rng::SplitMix64;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Opt, Payment, Profile};
use vellum_card::effect::Prevention;

/// "{T}: Add {C}{C}. This land deals 2 damage to you."
static TOMB: CardDef = vellum_card::definition::card(
    "Test Tomb",
    &[Face {
        types: Types::LAND,
        abilities: &[Ability::mana_then(
            Cost::TAP,
            &sequence(&[
                add_mana(you(), ManaSet::of(ManaColor::Colorless, 2)),
                deal_damage_to(you(), 2),
            ]),
        )],
        ..Face::EMPTY
    }],
);

/// "{T}: Add {C}. This land deals 1 damage to you."
static PAIN: CardDef = vellum_card::definition::card(
    "Test Pain",
    &[Face {
        types: Types::LAND,
        abilities: &[Ability::mana_then(
            Cost::TAP,
            &sequence(&[
                add_mana(you(), ManaSet::one(ManaColor::Colorless)),
                deal_damage_to(you(), 1),
            ]),
        )],
        ..Face::EMPTY
    }],
);

static TWO: CardDef = vellum_card::definition::card(
    "Test Two",
    &[Face {
        types: Types::SORCERY,
        cost: vellum_card::mana("{2}"),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static THREE: CardDef = vellum_card::definition::card(
    "Test Three",
    &[Face {
        types: Types::SORCERY,
        cost: vellum_card::mana("{3}"),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static WHITE_TWO: CardDef = vellum_card::definition::card(
    "Test White Two",
    &[Face {
        types: Types::SORCERY,
        cost: vellum_card::mana("{W}{W}"),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Prevent the next 2 damage that would be dealt to you this turn."
static SHIELD: CardDef = vellum_card::definition::card(
    "Test Shield",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell().effect(&Effect::PreventDamage {
            to: Recipients::Players(you()),
            prevention: Prevention::Next(2),
            from: None,
            side: vellum_card::PreventSide::To,
            combat_only: false,
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

fn game(payment: Payment) -> Game {
    static CARDS: CardTable =
        CardTable::new(&[&LAND, &TOMB, &PAIN, &TWO, &THREE, &WHITE_TWO, &SHIELD]);
    let deck = &[
        (30, LAND.name),
        (4, TOMB.name),
        (4, PAIN.name),
        (2, TWO.name),
        (2, THREE.name),
        (2, WHITE_TWO.name),
        (2, SHIELD.name),
    ];
    Game::with(
        &CARDS,
        deck,
        Profile {
            payment,
            ..Profile::EXACT
        },
    )
}

/// Brings the layers up to date after the test changed the board directly.
fn refresh(g: &mut Game) {
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut Sink::default()).unwrap();
}

fn life(g: &Game) -> i16 {
    g.s.player(g.me).life()
}

/// Taps `slot` for {C} with the stack empty, with a land in hand so that the player keeps
/// priority.
fn tap_at_priority(g: &mut Game, slot: Slot) {
    g.give(g.me, LAND.name, Zone::Hand);
    g.pick(Opt::Mana {
        slot,
        color: ManaColor::Colorless,
    });
}

#[test]
fn tapping_the_source_adds_its_mana_and_deals_its_damage_with_the_stack_empty() {
    let mut g = game(Payment::Manual);
    let tomb = g.give(g.me, TOMB.name, Zone::Battlefield);
    tap_at_priority(&mut g, tomb);
    assert!(g.s.object(tomb).is_tapped());
    assert_eq!(g.s.player(g.me).mana()[ManaColor::Colorless], 2);
    assert_eq!(life(&g), 18);
}

#[test]
fn tapping_the_source_in_a_payment_deals_its_damage() {
    for payment in [Payment::Manual, Payment::KeepMostPayable, Payment::Greedy] {
        let mut g = game(payment);
        let tomb = g.give(g.me, TOMB.name, Zone::Battlefield);
        let spell = g.give(g.me, TWO.name, Zone::Hand);
        g.pick(cast(spell));
        // A manual payment with one way to pay pays it with no decision.
        if g.s.object(spell).zone() != Zone::Stack {
            g.pick_object(tomb);
        }
        assert_eq!(g.s.object(spell).zone(), Zone::Stack, "{payment:?}");
        assert!(g.s.object(tomb).is_tapped(), "{payment:?}");
        assert_eq!(life(&g), 18, "{payment:?}");
        assert_eq!(g.s.player(g.me).mana()[ManaColor::Colorless], 0);
    }
}

#[test]
fn the_damage_of_a_mana_ability_can_be_prevented() {
    let mut g = game(Payment::Manual);
    let tomb = g.give(g.me, TOMB.name, Zone::Battlefield);
    let shield = g.give(g.me, SHIELD.name, Zone::Hand);
    g.pick(cast(shield));
    g.pass_both();
    assert_eq!(g.s.object(shield).zone(), Zone::Graveyard);
    tap_at_priority(&mut g, tomb);
    assert_eq!(g.s.player(g.me).mana()[ManaColor::Colorless], 2);
    assert_eq!(life(&g), 20);
}

#[test]
fn a_payment_the_other_sources_can_make_leaves_the_costly_source_untapped() {
    for payment in [Payment::KeepMostPayable, Payment::Greedy] {
        let mut g = game(payment);
        let tomb = g.give(g.me, TOMB.name, Zone::Battlefield);
        let lands = [0; 2].map(|_| g.give(g.me, LAND.name, Zone::Battlefield));
        // Tapping the Tomb would keep this payable: the damage outweighs it.
        g.give(g.me, WHITE_TWO.name, Zone::Hand);
        let spell = g.give(g.me, TWO.name, Zone::Hand);
        g.pick(cast(spell));
        assert_eq!(g.s.object(spell).zone(), Zone::Stack, "{payment:?}");
        assert!(!g.s.object(tomb).is_tapped(), "{payment:?}");
        assert!(
            lands.iter().all(|&l| g.s.object(l).is_tapped()),
            "{payment:?}"
        );
        assert_eq!(life(&g), 20, "{payment:?}");
    }
}

#[test]
fn a_payment_only_the_costly_source_can_complete_taps_it() {
    for payment in [Payment::KeepMostPayable, Payment::Greedy] {
        let mut g = game(payment);
        let tomb = g.give(g.me, TOMB.name, Zone::Battlefield);
        let land = g.give(g.me, LAND.name, Zone::Battlefield);
        let spell = g.give(g.me, THREE.name, Zone::Hand);
        g.pick(cast(spell));
        assert_eq!(g.s.object(spell).zone(), Zone::Stack, "{payment:?}");
        assert!(g.s.object(tomb).is_tapped(), "{payment:?}");
        assert!(g.s.object(land).is_tapped(), "{payment:?}");
        assert_eq!(life(&g), 18, "{payment:?}");
    }
}

/// The plans for `cost`, each as whether it taps `slot` and the life its payer has after it.
fn plans_tapping(g: &Game, cost: ManaCost, slot: Slot, greedy: bool) -> Vec<(bool, i16)> {
    let plans = mana::plans(
        &g.s,
        &g.t,
        &mut Sink::default(),
        g.me,
        cost,
        Bitboard::EMPTY,
        greedy,
        Paying::NOTHING,
    )
    .unwrap();
    plans
        .iter()
        .map(|plan| {
            let mut paid = g.s;
            let (t, me) = (&g.t, g.me);
            let sink = &mut Sink::default();
            mana::pay(
                &mut paid,
                t,
                sink,
                me,
                cost,
                Bitboard::EMPTY,
                plan,
                Paying::NOTHING,
            )
            .unwrap();
            (paid.object(slot).is_tapped(), paid.player(g.me).life())
        })
        .collect()
}

#[test]
fn a_plan_that_would_kill_its_payer_is_offered_last() {
    let mut g = game(Payment::KeepMostPayable);
    let tomb = g.give(g.me, TOMB.name, Zone::Battlefield);
    g.give(g.me, PAIN.name, Zone::Battlefield);
    g.give(g.me, LAND.name, Zone::Battlefield);
    let me = g.me;
    g.s.board().set_life(me, 2);
    refresh(&mut g);
    let cost = ManaCost::new(2, [0; 6]);
    // The Tomb alone, or the Pain and the land: each taps one costly source, and only the
    // Tomb's 2 damage takes the payer to 0.
    assert_eq!(
        plans_tapping(&g, cost, tomb, false),
        [(false, 1), (true, 0)]
    );
    assert_eq!(plans_tapping(&g, cost, tomb, true), [(false, 1)]);
}

/// The test sources a seeded board draws from: plain, costly and costly for each mana.
const SOURCES: [&str; 3] = ["Test Land", "Test Tomb", "Test Pain"];

#[test]
fn the_reference_payer_agrees_with_the_solver_on_boards_with_costly_sources() {
    let mut rng = SplitMix64::new(23);
    let mut payable_positions = 0;
    let mut costly_needed = 0;
    for _ in 0..200 {
        let mut g = game(Payment::KeepMostPayable);
        let mut costly = Vec::new();
        let mut names = Vec::new();
        for _ in 0..rng.below(5) {
            let name = SOURCES[rng.below(SOURCES.len() as u64) as usize];
            let slot = g.give(g.me, name, Zone::Battlefield);
            names.push(name);
            if name != LAND.name {
                costly.push(slot);
            }
        }
        refresh(&mut g);
        let cost = ManaCost::new(rng.below(4) as u8, [rng.below(2) as u8, 0, 0, 0, 0, 0]);
        let context = format!("{cost:?} from {names:?}");
        let (s, t, me) = (&g.s, &g.t, g.me);
        let expected = crate::facade::reference::reference_payable(s, t, me, cost);
        let none = Bitboard::EMPTY;
        let payable = mana::payable(s, t, me, cost, none, Paying::NOTHING).unwrap();
        assert_eq!(Some(payable), expected, "{context}");
        // Whether the cost can be paid without any costly source, as the reference says it of
        // the board with every costly source tapped.
        let mut without = g.s;
        for &slot in &costly {
            without.board().set_tapped(slot, true);
        }
        crate::facade::continuous::layers::refresh(&mut without, t, &mut Sink::default()).unwrap();
        let plain =
            crate::facade::reference::reference_payable(&without, t, me, cost) == Some(true);
        for greedy in [false, true] {
            let plans = costly
                .iter()
                .map(|&slot| plans_tapping(&g, cost, slot, greedy))
                .collect::<Vec<_>>();
            let offered = mana::plans(
                s,
                t,
                &mut Sink::default(),
                me,
                cost,
                none,
                greedy,
                Paying::NOTHING,
            )
            .unwrap()
            .len();
            assert_eq!(offered > 0, payable, "{context}");
            if plain {
                assert!(
                    plans.iter().flatten().all(|&(tapped, _)| !tapped),
                    "a plan taps a costly source the lands make unneeded: {context}"
                );
            }
        }
        payable_positions += usize::from(payable);
        costly_needed += usize::from(payable && !plain);
    }
    assert!(payable_positions > 50, "only {payable_positions} payable");
    assert!(
        costly_needed > 10,
        "only {costly_needed} need a costly source"
    );
}
