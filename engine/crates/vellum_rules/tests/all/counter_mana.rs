//! Mana abilities whose cost removes a counter from their source, with or without {T}: "{T},
//! Remove a mining counter from this land: Add one mana of any color." and "Remove a charge
//! counter from this artifact: Add one mana of any color." The source makes mana only while it
//! has such a counter, and without {T} once for each. The mana solver and the reference payer,
//! which plays every sequence of mana abilities, must agree on each.

use super::LAND;
use super::cast::{Game, cast, index_of};
use crate::facade::bitboard::Bitboard;
use crate::facade::ids::Slot;
use crate::facade::mana::{self, Paying};
use crate::facade::replacement::event::Sink;
use crate::facade::{CardTable, Opt, Payment, Profile, reference};
use vellum_card::effect::build::{add_mana, if_then, sacrifice, sequence, you};
use vellum_card::{
    Ability, AbilityIx, Amount, CardDef, Comparison, Condition, Cost, CostPart, CounterKind, Face,
    ManaColor, ManaCost, ManaSet, ObjectAbility, Objects, Purpose, Types, Zone,
};

static NO_MINING_COUNTERS: Condition = Condition::Compare(
    Amount::Counters(Objects::This, CounterKind::Mining),
    Comparison::AtMost,
    Amount::Fixed(0),
);

/// "{T}, Remove a mining counter from this land: Add one mana of any color. If there are no
/// mining counters on this land, sacrifice it."
static MINE: CardDef = vellum_card::definition::card(
    "Test Mine",
    &[Face {
        types: Types::LAND,
        abilities: &[Ability::mana_then(
            Cost::of_parts(&[CostPart::TAP, CostPart::remove(CounterKind::Mining)]),
            &sequence(&[
                add_mana(you(), ManaSet::any_color(1)),
                if_then(NO_MINING_COUNTERS, &sacrifice(Objects::This)),
            ]),
        )],
        ..Face::EMPTY
    }],
);

/// "Remove a charge counter from this artifact: Add one mana of any color."
static PRISM: CardDef = vellum_card::definition::card(
    "Test Prism",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::mana(
            Cost::of_parts(&[CostPart::remove(CounterKind::Charge)]),
            ManaSet::any_color(1),
        )],
        has_mana_cost: true,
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

fn game(payment: Payment) -> Game {
    static CARDS: CardTable = CardTable::new(&[&LAND, &MINE, &PRISM, &TWO]);
    let deck = &[
        (30, LAND.name),
        (4, MINE.name),
        (4, PRISM.name),
        (2, TWO.name),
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

/// Puts `name` onto the battlefield under the player's control with `n` counters of `kind`.
fn with_counters(g: &mut Game, name: &str, kind: CounterKind, n: u8) -> Slot {
    let slot = g.give(g.me, name, Zone::Battlefield);
    g.s.board().set_counters(slot, kind, n).unwrap();
    slot
}

fn generic(n: u8) -> ManaCost {
    ManaCost::new(n, [0; 6])
}

/// Whether the solver finds a plan for `cost`, having checked that the reference payer agrees.
fn payable(g: &mut Game, cost: ManaCost) -> bool {
    g.current();
    let plans = mana::plans(
        &g.s,
        &g.t,
        &mut Sink::off(),
        g.me,
        cost,
        Bitboard::EMPTY,
        false,
        Paying::NOTHING,
    )
    .unwrap();
    let found = !plans.is_empty();
    assert_eq!(
        reference::reference_sequences(&g.s, &g.t, g.me, cost),
        Some(found),
        "{cost:?}"
    );
    found
}

#[test]
fn one_activation_of_the_mine_and_a_land_pay_for_a_two_mana_spell() {
    for payment in [Payment::KeepMostPayable, Payment::Greedy] {
        let mut g = game(payment);
        let mine = with_counters(&mut g, MINE.name, CounterKind::Mining, 3);
        let land = g.give(g.me, LAND.name, Zone::Battlefield);
        assert!(payable(&mut g, generic(2)), "{payment:?}");
        assert!(!payable(&mut g, generic(3)), "{payment:?}");
        let spell = g.give(g.me, TWO.name, Zone::Hand);
        g.pick(cast(spell));
        assert_eq!(g.s.object(spell).zone(), Zone::Stack, "{payment:?}");
        assert!(g.s.object(mine).is_tapped(), "{payment:?}");
        assert!(g.s.object(land).is_tapped(), "{payment:?}");
        assert_eq!(g.s.counters_of(mine, CounterKind::Mining), 2, "{payment:?}");
        assert_eq!(g.s.object(mine).zone(), Zone::Battlefield, "{payment:?}");
        assert_eq!(g.s.player(g.me).mana().amounts(), [0; 6], "{payment:?}");
    }
}

#[test]
fn removing_the_last_mining_counter_sacrifices_the_mine() {
    let mut g = game(Payment::KeepMostPayable);
    let mine = with_counters(&mut g, MINE.name, CounterKind::Mining, 1);
    g.give(g.me, LAND.name, Zone::Battlefield);
    let spell = g.give(g.me, TWO.name, Zone::Hand);
    g.pick(cast(spell));
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    assert_eq!(g.s.object(mine).zone(), Zone::Graveyard);
}

/// A source without the counter its cost removes makes no mana (see CR 118.3).
#[test]
fn a_source_with_no_counters_makes_no_mana() {
    let mut g = game(Payment::KeepMostPayable);
    g.give(g.me, MINE.name, Zone::Battlefield);
    g.give(g.me, PRISM.name, Zone::Battlefield);
    g.give(g.me, LAND.name, Zone::Battlefield);
    assert!(payable(&mut g, generic(1)));
    assert!(!payable(&mut g, generic(2)));
}

/// Without {T}, the ability can be activated once for each counter, in one payment.
#[test]
fn a_source_without_a_tap_cost_makes_mana_once_for_each_counter() {
    let mut g = game(Payment::KeepMostPayable);
    let prism = with_counters(&mut g, PRISM.name, CounterKind::Charge, 2);
    assert!(payable(&mut g, generic(2)));
    assert!(!payable(&mut g, generic(3)));
    let spell = g.give(g.me, TWO.name, Zone::Hand);
    g.pick(cast(spell));
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    assert_eq!(g.s.counters_of(prism, CounterKind::Charge), 0);
    assert!(!g.s.object(prism).is_tapped());
}

#[test]
fn a_counter_removed_by_another_effect_lowers_what_the_source_makes() {
    let mut g = game(Payment::KeepMostPayable);
    let prism = with_counters(&mut g, PRISM.name, CounterKind::Charge, 2);
    assert!(payable(&mut g, generic(2)));
    g.s.board()
        .set_counters(prism, CounterKind::Charge, 1)
        .unwrap();
    assert!(!payable(&mut g, generic(2)));
    assert!(payable(&mut g, generic(1)));
}

/// An ordinary mana ability may be activated at priority, as well as during a payment (see
/// CR 605.3a).
#[test]
fn the_ability_is_offered_at_priority_and_removes_a_counter() {
    let mut g = game(Payment::Manual);
    let prism = with_counters(&mut g, PRISM.name, CounterKind::Charge, 1);
    // A land to play keeps the player's priority.
    g.give(g.me, LAND.name, Zone::Hand);
    let activate = Opt::Activate {
        slot: prism,
        ability: ObjectAbility::Own(AbilityIx::new(0)),
    };
    let d = g.current();
    assert!(index_of(&d, activate).is_some());
    g.pick(activate);
    assert_eq!(g.current().prompt.purpose, Purpose::ManaColor);
    g.pick(Opt::Number(ManaColor::Green.index() as u8));
    assert_eq!(g.s.counters_of(prism, CounterKind::Charge), 0);
    assert_eq!(g.s.player(g.me).mana()[ManaColor::Green], 1);
    // With no counter left, it is offered no more.
    let d = g.current();
    assert!(index_of(&d, activate).is_none());
}
