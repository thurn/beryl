//! Flashback printed on a card, with a cost that is not mana, and flashback an effect grants,
//! with test-only cards.

use vellum_card::effect::build::{counter, return_to_battlefield, target};
use vellum_card::{RuleChange, SpellCost};

use super::LAND;
use super::cast::{BEAR as OTHER_BEAR, Game, ISLAND, SNAPBACK, cast, index_of};
use crate::facade::card::{
    Ability, CardDef, CastingOption, Castings, CostPart, Face, FaceIx, ManaCost, Players,
    TargetKind, TargetSpec, Types,
};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

const CREATURE: Filter = Filter::Types(Types::CREATURE);

static BEAR: CardDef = vellum_card::card(
    "Test Flashback Bear",
    &[Face {
        types: Types::CREATURE,
        cost: ManaCost::generic(2),
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Return target creature card from your graveyard to the battlefield. Flashback--Sacrifice
/// three creatures."
static RETURN: CardDef = vellum_card::card(
    "Test Flashback Return",
    &[Face {
        types: Types::SORCERY,
        cost: ManaCost::generic(4),
        casting: &[CastingOption::Flashback {
            cost: ManaCost::NONE,
            parts: &[CostPart::sacrifice_n(CREATURE, 3)],
        }],
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::one(
                TargetKind::GraveyardCard,
                Filter::All(&[CREATURE, Filter::Whose(&Players::You)]),
            )])
            .effect(&return_to_battlefield(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Flashback {1}{W}" on a sorcery that does nothing else, for the rendering of a mana cost.
static MANA_FLASHBACK: CardDef = vellum_card::card(
    "Test Flashback Mana",
    &[Face {
        types: Types::SORCERY,
        cost: ManaCost::generic(1),
        casting: &[CastingOption::Flashback {
            cost: ManaCost::new(1, [1, 0, 0, 0, 0, 0]),
            parts: &[],
        }],
        abilities: &[Ability::spell()],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Counter target spell."
static COUNTER: CardDef = vellum_card::card(
    "Test Flashback Counter",
    &[Face {
        types: Types::INSTANT,
        cost: ManaCost::NONE,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::one(TargetKind::Spell, Filter::Any)])
            .effect(&counter(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Sorcery spells cost {1} more to cast."
static TAX_RULE: RuleChange = RuleChange::spell_costs(
    Players::EachPlayer,
    Filter::Types(Types::SORCERY),
    SpellCost::More(1),
);
static TAX: CardDef = vellum_card::card(
    "Test Flashback Tax",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&TAX_RULE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &ISLAND,
    &BEAR,
    &RETURN,
    &MANA_FLASHBACK,
    &COUNTER,
    &TAX,
    &SNAPBACK,
    &OTHER_BEAR,
]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (4, "Test Island"),
    (8, "Test Flashback Bear"),
    (2, "Test Flashback Return"),
    (1, "Test Flashback Mana"),
    (1, "Test Flashback Counter"),
    (1, "Test Flashback Tax"),
    (1, "Test Snapback"),
    (1, "Test Bear"),
];

/// The flashback option, the first the face lists.
const FLASHBACK: Castings = Castings::only(0);

fn flashback(slot: Slot) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: FLASHBACK,
    }
}

/// A game with the return spell and one creature card in P0's graveyard and `creatures` bears
/// on their battlefield. Returns the spell, the creature card and the bears.
fn setup(creatures: usize) -> (Game, Slot, Slot, Vec<Slot>) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let dead = g.give(g.me, BEAR.name, Zone::Graveyard);
    let spell = g.give(g.me, RETURN.name, Zone::Graveyard);
    let bears = (0..creatures)
        .map(|_| g.give(g.me, BEAR.name, Zone::Battlefield))
        .collect();
    (g, spell, dead, bears)
}

/// Answers each decision of the cast with its first candidate until the spell is cast and
/// its caster has priority.
fn finish_casting(g: &mut Game) {
    while g.current().kind != DecisionKind::Priority {
        g.choose(Choice(0));
    }
}

#[test]
fn a_card_is_cast_from_the_graveyard_by_sacrificing_three_creatures_and_exiled() {
    let (mut g, spell, dead, bears) = setup(3);
    let decision = g.current();
    assert!(crate::facade::casting::castable_from_graveyard(&g.s, &g.t, g.me).contains(spell));
    assert!(index_of(&decision, cast(spell)).is_none());
    g.pick(flashback(spell));
    finish_casting(&mut g);
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    for &bear in &bears {
        assert_eq!(g.s.object(bear).zone(), Zone::Graveyard);
    }
    assert!(crate::facade::keywords::flashback::paid(
        &g.s,
        g.s.object_ref(spell)
    ));

    g.pass_both();
    assert_eq!(g.s.object(dead).zone(), Zone::Battlefield);
    assert_eq!(g.s.object(spell).zone(), Zone::Exile);
    assert!(g.s.zone(ZoneKey::Of(g.me, Zone::Exile)).contains(spell));
}

#[test]
fn a_spell_cast_for_its_flashback_cost_and_countered_is_exiled() {
    let (mut g, spell, dead, _) = setup(3);
    let answer = g.give(g.them, COUNTER.name, Zone::Hand);
    g.pick(flashback(spell));
    finish_casting(&mut g);
    // P0 passes; P1 counters the spell, its only target.
    g.choose(Choice(0));
    g.pick(cast(answer));
    finish_casting(&mut g);
    g.pass_both();
    assert_eq!(g.s.object(answer).zone(), Zone::Graveyard);
    assert_eq!(
        g.s.object(dead).zone(),
        Zone::Graveyard,
        "the spell didn't resolve"
    );
    assert_eq!(g.s.object(spell).zone(), Zone::Exile);
}

#[test]
fn a_flashback_cost_of_three_creatures_is_not_offered_with_two() {
    let (mut g, spell, _, _) = setup(2);
    assert!(!g.offers_cast(spell));
    g.give(g.me, BEAR.name, Zone::Battlefield);
    assert!(g.offers_cast(spell));
}

/// Targets are chosen before costs are paid (see CR 601.2c and CR 601.2h), so the creatures
/// sacrificed to the spell can't be its target: they are on the battlefield as it is chosen.
#[test]
fn the_target_is_chosen_before_the_creatures_are_sacrificed() {
    let (mut g, spell, dead, bears) = setup(3);
    // A second, different creature card there, so the target is asked.
    let other = g.give(g.me, OTHER_BEAR.name, Zone::Graveyard);
    g.pick(flashback(spell));
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::Target, "{d:?}");
    for &bear in &bears {
        assert_eq!(g.s.object(bear).zone(), Zone::Battlefield);
    }
    g.pick_object(dead);
    finish_casting(&mut g);
    for &bear in &bears {
        assert_eq!(g.s.object(bear).zone(), Zone::Graveyard);
    }
    g.pass_both();
    assert_eq!(g.s.object(dead).zone(), Zone::Battlefield);
    assert_eq!(g.s.object(other).zone(), Zone::Graveyard);
}

#[test]
fn a_cost_increase_is_owed_on_top_of_a_flashback_cost() {
    let (mut g, spell, _, _) = setup(3);
    g.give(g.me, TAX.name, Zone::Battlefield);
    assert!(!g.offers_cast(spell), "the {{1}} more can't be paid");
    let land = g.give(g.me, LAND.name, Zone::Battlefield);
    g.pick(flashback(spell));
    finish_casting(&mut g);
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    assert!(g.s.object(land).is_tapped());
}

#[test]
fn granted_flashback_still_casts_for_the_mana_cost_and_exiles() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.me, ISLAND.name, Zone::Battlefield);
    let land = g.give(g.me, LAND.name, Zone::Battlefield);
    let card = g.give(g.me, MANA_FLASHBACK.name, Zone::Graveyard);
    let snapback = g.give(g.me, SNAPBACK.name, Zone::Hand);
    g.pick(cast(snapback));
    g.pass_both();
    // Granted flashback is a permission for the card's mana cost, a plain cast; its printed
    // flashback is not payable with no white left.
    assert!(index_of(&g.current(), flashback(card)).is_none());
    g.pick(cast(card));
    finish_casting(&mut g);
    assert!(g.s.object(land).is_tapped());
    g.pass_both();
    assert_eq!(g.s.object(card).zone(), Zone::Exile);
}

#[test]
fn printed_flashback_renders_its_cost_and_reminder() {
    let last = |def| {
        vellum_card::render::render_face(def, FaceIx::FRONT)
            .lines()
            .last()
            .unwrap()
            .to_owned()
    };
    assert_eq!(
        last(&RETURN),
        "Flashback—Sacrifice three creatures. (You may cast this card from your graveyard for \
         its flashback cost. Then exile it.)"
    );
    assert_eq!(
        last(&MANA_FLASHBACK),
        "Flashback {1}{W} (You may cast this card from your graveyard for its flashback cost. \
         Then exile it.)"
    );
}
