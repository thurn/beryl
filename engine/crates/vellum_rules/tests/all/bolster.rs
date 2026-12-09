//! Bolster chooses a creature with the least toughness among its controller's creatures, as
//! the instruction resolves and without targeting it, and puts +1/+1 counters on it.

use vellum_card::prelude::*;
use vellum_card::{ColorWords, KeywordEffect};

use super::LAND;
use super::cast::Game;
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile, Slot};

const fn creature(toughness: i8) -> Face {
    Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(toughness),
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

static ONE: CardDef = card("Test One Toughness", &[creature(1)]);
static ONE_AGAIN: CardDef = card("Test Other One Toughness", &[creature(1)]);
static THREE: CardDef = card("Test Three Toughness", &[creature(3)]);

/// A 1/4 whose own static ability gives it -0/-3: a 1/1 as the game sees it.
static SHRUNK: CardDef = card(
    "Test Shrunk",
    &[Face {
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: None,
            modifications: &[Modification::ModifyPt(0, -3)],
        })],
        ..creature(4)
    }],
);

/// A 1/1 with hexproof and protection from green, tied with [`ONE`].
static WARDED: CardDef = card(
    "Test Warded",
    &[Face {
        keywords: Keywords::HEXPROOF,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: None,
            modifications: &[Modification::AddProtection(Protection::ColorWords(
                ColorWords::new(Colors::GREEN),
            ))],
        })],
        ..creature(1)
    }],
);

static BOLSTER_TWO: Effect = bolster(2);

/// A 1/1 with "When this creature enters, bolster 2."
static BOLSTERER: CardDef = card(
    "Test Bolsterer",
    &[Face {
        abilities: &[when_enters(&BOLSTER_TWO)],
        ..creature(1)
    }],
);

/// A green sorcery that says "Bolster 2."
static SPELL: CardDef = card(
    "Test Bolster",
    &[Face {
        types: Types::SORCERY,
        colors: Colors::GREEN,
        abilities: &[Ability::spell().effect(&BOLSTER_TWO)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Bolster X." for {X}.
static SPELL_X: CardDef = card(
    "Test Bolster X",
    &[Face {
        types: Types::SORCERY,
        abilities: &[
            Ability::spell().effect(&Effect::Keyword(&KeywordEffect::Bolster {
                player: Players::You,
                count: Amount::X,
            })),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }
    .cost(mana("{X}"))],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND, &ONE, &ONE_AGAIN, &THREE, &SHRUNK, &WARDED, &BOLSTERER, &SPELL, &SPELL_X,
]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (1, "Test One Toughness"),
    (1, "Test Other One Toughness"),
    (1, "Test Three Toughness"),
    (1, "Test Shrunk"),
    (1, "Test Warded"),
    (1, "Test Bolsterer"),
    (1, "Test Bolster"),
    (1, "Test Bolster X"),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Casts the card named `name` from `me`'s hand and lets it resolve.
fn cast(g: &mut Game, name: &str) {
    let slot = g.give(g.me, name, Zone::Hand);
    g.pick(Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    });
    g.pass_both();
}

fn plus_ones(g: &Game, slot: Slot) -> u32 {
    g.s.counters_of(slot, CounterKind::PlusOne).into()
}

#[test]
fn bolster_asks_which_of_the_tied_creatures_gets_the_counters() {
    let mut g = game();
    let first = g.give(g.me, ONE.name, Zone::Battlefield);
    let second = g.give(g.me, ONE_AGAIN.name, Zone::Battlefield);
    let three = g.give(g.me, THREE.name, Zone::Battlefield);
    let theirs = g.give(g.them, SHRUNK.name, Zone::Battlefield);
    cast(&mut g, SPELL.name);

    let decision = g.decide();
    assert_eq!(decision.kind, DecisionKind::ChooseObject);
    assert_eq!(
        decision.len(),
        2,
        "only the two tied creatures: {decision:?}"
    );
    g.pick_object(second);

    assert_eq!(plus_ones(&g, second), 2);
    for slot in [first, three, theirs] {
        assert_eq!(plus_ones(&g, slot), 0);
    }
}

#[test]
fn the_bolstering_creature_can_get_its_own_counters() {
    let mut g = game();
    let three = g.give(g.me, THREE.name, Zone::Battlefield);
    cast(&mut g, BOLSTERER.name);
    // The enters trigger resolves without a question: the new 1/1 is alone at the least.
    g.pass_both();
    let bolsterer =
        g.s.battlefield()
            .iter()
            .copied()
            .find(|&slot| g.s.definition_name(&g.t, slot) == BOLSTERER.name)
            .expect("the bolstering creature entered");
    assert_eq!(plus_ones(&g, bolsterer), 2);
    assert_eq!(plus_ones(&g, three), 0);
    assert_eq!(g.current().kind, DecisionKind::Priority);
}

#[test]
fn bolster_reads_toughness_as_continuous_effects_leave_it() {
    let mut g = game();
    let shrunk = g.give(g.me, SHRUNK.name, Zone::Battlefield);
    let three = g.give(g.me, THREE.name, Zone::Battlefield);
    cast(&mut g, SPELL.name);
    // Printed 4, now 1: it alone has the least toughness, so nothing is asked.
    assert_eq!(g.current().kind, DecisionKind::Priority);
    assert_eq!(plus_ones(&g, shrunk), 2);
    assert_eq!(plus_ones(&g, three), 0);
}

#[test]
fn bolster_with_no_creature_does_nothing_and_asks_nothing() {
    let mut g = game();
    let theirs = g.give(g.them, ONE.name, Zone::Battlefield);
    cast(&mut g, SPELL.name);
    assert_eq!(g.current().kind, DecisionKind::Priority);
    assert_eq!(plus_ones(&g, theirs), 0);
}

#[test]
fn bolster_zero_puts_no_counters_and_asks_nothing() {
    let mut g = game();
    let first = g.give(g.me, ONE.name, Zone::Battlefield);
    let second = g.give(g.me, ONE_AGAIN.name, Zone::Battlefield);
    // With no mana, only X = 0 can be paid.
    cast(&mut g, SPELL_X.name);
    assert_eq!(g.current().kind, DecisionKind::Priority);
    assert_eq!(plus_ones(&g, first), 0);
    assert_eq!(plus_ones(&g, second), 0);
}

#[test]
fn bolster_can_choose_a_creature_with_hexproof_and_protection() {
    let mut g = game();
    let one = g.give(g.me, ONE.name, Zone::Battlefield);
    let warded = g.give(g.me, WARDED.name, Zone::Battlefield);
    cast(&mut g, SPELL.name);
    let decision = g.decide();
    assert_eq!(decision.kind, DecisionKind::ChooseObject);
    assert_eq!(decision.len(), 2, "{decision:?}");
    g.pick_object(warded);
    assert_eq!(plus_ones(&g, warded), 2);
    assert_eq!(plus_ones(&g, one), 0);
}
