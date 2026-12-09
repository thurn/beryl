//! A spell whose own static ability makes it cost less for each permanent its caster controls,
//! as affinity for artifacts does ([CR 702.41a]): "“Affinity for [text]” means “This spell costs
//! you {1} less to cast for each [text] you control.”" Tested through casting, with test-only
//! cards.
//!
//! [CR 702.41a]: https://yawgatog.com/resources/magic-rules/#R70241a

use vellum_card::{AFFINITY_FOR_ARTIFACTS, ManaCost, Players, RuleChange, SpellCost};

use super::LAND;
use super::cast::{Game, ISLAND, cast};
use crate::facade::card::{Ability, CardDef, Cost, CostPart, Face, ManaColor, ManaSet, Types};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::table::Capability;
use crate::facade::{CardTable, Payment, Profile};

/// A sorcery costing {7}{U} with affinity for artifacts.
static AFFINITY: CardDef = vellum_card::definition::card(
    "Test Affinity",
    &[Face {
        types: Types::SORCERY,
        cost: ManaCost::new(7, [0, 1, 0, 0, 0, 0]),
        abilities: &[Ability::affinity(&AFFINITY_FOR_ARTIFACTS)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// An artifact creature costing {4} with affinity for artifacts.
static AFFINITY_CREATURE: CardDef = vellum_card::definition::card(
    "Test Affinity Creature",
    &[Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        cost: ManaCost::generic(4),
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::affinity(&AFFINITY_FOR_ARTIFACTS)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// A sorcery costing {2}, with no ability.
static PLAIN: CardDef = vellum_card::definition::card(
    "Test Plain Sorcery",
    &[Face {
        types: Types::SORCERY,
        cost: ManaCost::generic(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// An artifact with no ability.
static TRINKET: CardDef = vellum_card::definition::card(
    "Test Trinket",
    &[Face {
        types: Types::ARTIFACT,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// An artifact: "{T}, Sacrifice this artifact: Add {C}."
static MANA_TRINKET: CardDef = vellum_card::definition::card(
    "Test Mana Trinket",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::mana(
            Cost::of_parts(&[CostPart::TAP, CostPart::SACRIFICE]),
            ManaSet::one(ManaColor::Colorless),
        )],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Each spell that would cost less than three mana to cast costs three mana to cast."
static FLOOR_RULE: RuleChange =
    RuleChange::spell_costs(Players::EachPlayer, Filter::Any, SpellCost::AtLeast(3));
static FLOOR: CardDef = vellum_card::definition::card(
    "Test Floor",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::rule_change(&FLOOR_RULE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &ISLAND,
    &AFFINITY,
    &AFFINITY_CREATURE,
    &PLAIN,
    &TRINKET,
    &MANA_TRINKET,
    &FLOOR,
]);

/// A game in which the player with priority controls `artifacts` Test Trinkets, `lands` Test
/// Lands (each {W}) and `islands` Test Islands, with Test Affinity in hand.
fn setup(artifacts: usize, lands: usize, islands: usize, payment: Payment) -> (Game, Slot) {
    let deck = &[
        (8, LAND.name),
        (2, ISLAND.name),
        (1, AFFINITY.name),
        (2, AFFINITY_CREATURE.name),
        (1, PLAIN.name),
        (10, TRINKET.name),
        (1, MANA_TRINKET.name),
        (1, FLOOR.name),
    ];
    let mut g = Game::with(
        &CARDS,
        deck,
        Profile {
            payment,
            ..Profile::EXACT
        },
    );
    for (name, count) in [
        (TRINKET.name, artifacts),
        (LAND.name, lands),
        (ISLAND.name, islands),
    ] {
        for _ in 0..count {
            g.give(g.me, name, Zone::Battlefield);
        }
    }
    let spell = g.give(g.me, AFFINITY.name, Zone::Hand);
    (g, spell)
}

/// Whether Test Affinity can be cast with `artifacts` artifacts, `lands` Test Lands and
/// `islands` Test Islands.
fn castable(artifacts: usize, lands: usize, islands: usize) -> bool {
    let (mut g, spell) = setup(artifacts, lands, islands, Payment::Greedy);
    g.offers_cast(spell)
}

/// The capability that has casting read a spell's own face is set in a game with affinity, so
/// a game without such a card reads nothing more (the capabilities test checks the other side).
#[test]
fn a_game_with_affinity_reads_the_spells_own_face() {
    let (g, _) = setup(0, 0, 0, Payment::Greedy);
    assert!(g.t.can(Capability::SelfCostReduction));
}

/// Seven generic mana with four artifacts costs three, and with nine it costs none: a reduction
/// takes generic mana only, and never below none ([CR 601.2f]): "If the mana component of the
/// total cost is reduced to nothing by cost reduction effects, it is considered to be {0}. It
/// can't be reduced to less than {0}." The colored mana is still owed.
///
/// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
#[test]
fn affinity_takes_one_generic_for_each_artifact() {
    assert!(castable(4, 2, 2), "{{3}}{{U}} with four lands");
    assert!(!castable(4, 1, 2), "{{3}}{{U}} with three lands");
    assert!(castable(9, 0, 1), "{{U}} with nine artifacts");
    assert!(!castable(9, 1, 0), "{{U}} still owes its blue mana");

    let (mut g, spell) = setup(4, 2, 2, Payment::Greedy);
    g.pick(cast(spell));
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    let untapped = (g.s.battlefield().iter()).filter(|&&slot| {
        g.s.copiable(slot).face(&g.t).types.intersects(Types::LAND) && !g.s.object(slot).is_tapped()
    });
    assert_eq!(untapped.count(), 0, "four lands paid {{3}}{{U}}");
}

/// A cost floor applies after every reduction ([CR 601.2f]): "Once the total cost is determined,
/// any effects that directly affect the total cost are applied." Nine artifacts take {7}{U} to
/// {U}, and the floor of three makes it {2}{U}.
///
/// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
#[test]
fn a_floor_applies_after_the_reduction() {
    let with_floor = |lands, islands| {
        let (mut g, spell) = setup(9, lands, islands, Payment::Greedy);
        g.give(g.me, FLOOR.name, Zone::Battlefield);
        g.offers_cast(spell)
    };
    assert!(with_floor(2, 1));
    assert!(!with_floor(1, 1));
}

/// The reduction is counted as the total cost is determined, and then locked in
/// ([CR 601.2f]): "Then the resulting total cost becomes “locked in.” If effects would change
/// the total cost after this time, they have no effect." An artifact sacrificed for mana to pay
/// it does not raise the cost: four artifacts, one of them sacrificed for {C}, with two lands
/// and an Island, pay {3}{U}.
///
/// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
#[test]
fn an_artifact_sacrificed_to_pay_does_not_raise_the_cost() {
    for payment in [Payment::Greedy, Payment::KeepMostPayable] {
        let (mut g, spell) = setup(3, 2, 1, payment);
        let trinket = g.give(g.me, MANA_TRINKET.name, Zone::Battlefield);
        let gone = g.s.object_ref(trinket);
        assert!(g.offers_cast(spell), "{payment:?}");
        g.pick(cast(spell));
        assert_eq!(g.s.object(spell).zone(), Zone::Stack, "{payment:?}");
        assert!(g.s.current(gone).is_none(), "{payment:?}: the trinket paid");
    }
}

/// Affinity works only on the stack (see [CR 702.41a]): "Affinity is a static ability that
/// functions while the spell with affinity is on the stack." A permanent with it makes no other
/// spell cost less.
///
/// [CR 702.41a]: https://yawgatog.com/resources/magic-rules/#R70241a
#[test]
fn a_permanent_with_affinity_makes_other_spells_cost_no_less() {
    let (mut g, _) = setup(4, 1, 0, Payment::Greedy);
    g.give(g.me, AFFINITY_CREATURE.name, Zone::Battlefield);
    let plain = g.give(g.me, PLAIN.name, Zone::Hand);
    assert!(!g.offers_cast(plain), "{{2}} with one land");
    let creature = g.give(g.me, AFFINITY_CREATURE.name, Zone::Hand);
    assert!(g.offers_cast(creature), "five artifacts take {{4}} to none");
}
