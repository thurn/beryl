//! Delve and convoke can share a cost even when the spell forbids spending mana.

use super::cast::{Game, cast};
use crate::facade::card::{
    Ability, Castings, Colors, Face, FaceIx, Keywords, ManaColor, ManaSet, Players, Purpose,
    RuleChange, Types,
};
use crate::facade::casting::castable_from_graveyard;
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};
use vellum_card::{CardDef, SpellCost, card, mana};

const KEYWORDS: Keywords = Keywords::DELVE.union(Keywords::CONVOKE);

static SPELL: CardDef = card(
    "Test Delving Creature",
    &[Face {
        cost: mana("{2}{B/G}{B/G}"),
        has_mana_cost: true,
        types: Types::CREATURE,
        keywords: KEYWORDS,
        power: Some(2),
        toughness: Some(2),
        abilities: &[
            Ability::cant_spend_mana(),
            Ability::cast_self_from(Zone::Graveyard),
        ],
        ..Face::EMPTY
    }],
);
static SORCERY: CardDef = card(
    "Test Delving Sorcery",
    &[Face {
        cost: mana("{2}{B/G}{G/W}"),
        has_mana_cost: true,
        types: Types::SORCERY,
        keywords: KEYWORDS,
        abilities: &[Ability::cant_spend_mana()],
        ..Face::EMPTY
    }],
);
static FOREST: CardDef = card(
    "Test Green Mana",
    &[Face::EMPTY
        .types(Types::LAND)
        .abilities(&[Ability::tap_for_mana(ManaSet::one(ManaColor::Green))])],
);
static GREEN: CardDef = card("Test Green Creature", &[body(Colors::GREEN)]);
static BLACK: CardDef = card("Test Black Creature", &[body(Colors::BLACK)]);
static BLACK_GREEN: CardDef = card(
    "Test Black Green Creature",
    &[body(Colors::BLACK.union(Colors::GREEN))],
);
static COLORLESS: CardDef = card("Test Colorless Creature", &[body(Colors::NONE)]);
static PERMITTER: CardDef = card(
    "Test Graveyard Permission",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::cast_from_graveyard_each_turn(&Filter::Any)])],
);

// Model the costs imposed by Thalia, Guardian of Thraben and Helm of Awakening.
static NONCREATURE: Filter = Filter::Not(&Filter::Types(Types::CREATURE));
static TAX: CardDef = card(
    "Test Noncreature Tax",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(&RuleChange::spell_costs(
            Players::EachPlayer,
            NONCREATURE,
            SpellCost::More(1),
        ))])],
);
static REDUCTION: CardDef = card(
    "Test Cost Reduction",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT)
        .abilities(&[Ability::rule_change(&RuleChange::spell_costs(
            Players::EachPlayer,
            Filter::Any,
            SpellCost::Less(1),
        ))])],
);
static FREE: CardDef = card(
    "Test Free Spells",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(&RuleChange::cast_without_paying(
            Players::You,
            Filter::Any,
            Some(Zone::Hand),
        ))])],
);

const fn body(colors: Colors) -> Face {
    Face {
        colors,
        has_mana_cost: true,
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        ..Face::EMPTY
    }
}

static CARDS: CardTable = CardTable::new(&[
    &SPELL,
    &SORCERY,
    &FOREST,
    &GREEN,
    &BLACK,
    &BLACK_GREEN,
    &COLORLESS,
    &PERMITTER,
    &TAX,
    &REDUCTION,
    &FREE,
]);
const DECK: &Decklist = &[
    (4, SPELL.name),
    (4, SORCERY.name),
    (20, FOREST.name),
    (2, GREEN.name),
    (2, BLACK.name),
    (2, BLACK_GREEN.name),
    (2, COLORLESS.name),
    (1, TAX.name),
    (1, REDUCTION.name),
    (1, FREE.name),
    (1, PERMITTER.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn put(g: &mut Game, card: &CardDef, zone: Zone) -> Slot {
    g.give(g.me, card.name, zone)
}

fn finish_payment(g: &mut Game) {
    for _ in 0..8 {
        let d = g.current();
        if d.kind == DecisionKind::Priority {
            return;
        }
        assert!(
            matches!(d.prompt.purpose, Purpose::Delve | Purpose::Convoke),
            "{d:?}"
        );
        g.choose(Choice(0));
    }
    panic!("paying a fixed cost did not finish");
}

#[test]
fn a_self_cast_delves_then_convokes_and_leaves_the_permanent_permission_available() {
    let mut g = game();
    let spell = put(&mut g, &SPELL, Zone::Graveyard);
    let other = put(&mut g, &COLORLESS, Zone::Graveyard);
    let delve = put(&mut g, &FOREST, Zone::Graveyard);
    let green = put(&mut g, &GREEN, Zone::Battlefield);
    let black_green = put(&mut g, &BLACK_GREEN, Zone::Battlefield);
    let generic = put(&mut g, &COLORLESS, Zone::Battlefield);
    let forest = put(&mut g, &FOREST, Zone::Battlefield);
    put(&mut g, &PERMITTER, Zone::Battlefield);
    g.current();
    assert!(castable_from_graveyard(&g.s, &g.t, g.me).contains(spell));

    g.pick(cast(spell));
    let question = g.current();
    assert_eq!(question.prompt.purpose, Purpose::Delve);
    assert!(!g.s.object(green).is_tapped());
    g.pick(Opt::Object(delve));
    finish_payment(&mut g);
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    assert_eq!(g.s.object(delve).zone(), Zone::Exile);
    assert!(g.s.object(green).is_tapped());
    assert!(g.s.object(black_green).is_tapped());
    assert_eq!(g.s.object(other).zone(), Zone::Graveyard);
    assert!(g.s.object(generic).is_tapped());
    assert!(!g.s.object(forest).is_tapped());
    g.pass_both();
    assert!(g.offers_cast(other));
}

#[test]
fn only_hybrid_choices_that_leave_the_spell_payable_are_offered() {
    let mut g = game();
    let spell = put(&mut g, &SORCERY, Zone::Hand);
    let green = put(&mut g, &GREEN, Zone::Battlefield);
    let black = put(&mut g, &BLACK, Zone::Battlefield);
    let _ = put(&mut g, &FOREST, Zone::Graveyard);
    let _ = put(&mut g, &FOREST, Zone::Graveyard);
    g.pick(cast(spell));
    let decision = g.current();
    assert_eq!(decision.prompt.purpose, Purpose::Convoke);
    let offered = |opt| super::cast::index_of(&decision, opt).is_some();
    assert!(!offered(Opt::ConvokeHybrid {
        slot: green,
        pair: Colors::BLACK.union(Colors::GREEN).0
    }));
    assert!(offered(Opt::ConvokeHybrid {
        slot: green,
        pair: Colors::GREEN.union(Colors::WHITE).0
    }));
    assert!(offered(Opt::Object(black)));
    finish_payment(&mut g);
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
}

#[test]
fn the_tax_and_reduction_apply_to_the_total_and_mana_cannot_replace_a_missing_creature() {
    let mut g = game();
    let spell = put(&mut g, &SORCERY, Zone::Hand);
    let creature = put(&mut g, &SPELL, Zone::Hand);
    g.give(g.them, TAX.name, Zone::Battlefield);
    for _ in 0..5 {
        put(&mut g, &FOREST, Zone::Battlefield);
    }
    for _ in 0..2 {
        put(&mut g, &FOREST, Zone::Graveyard);
    }
    put(&mut g, &GREEN, Zone::Battlefield);
    assert!(!g.offers_cast(spell));
    put(&mut g, &BLACK, Zone::Battlefield);
    assert!(!g.offers_cast(spell));
    assert!(
        g.offers_cast(creature),
        "the noncreature tax does not apply to creatures"
    );
    g.give(g.me, REDUCTION.name, Zone::Battlefield);
    assert!(g.offers_cast(spell));
    g.pick(cast(spell));
    finish_payment(&mut g);
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
}

#[test]
fn a_free_alternative_cost_spends_zero_mana() {
    let mut g = game();
    let spell = put(&mut g, &SPELL, Zone::Hand);
    g.give(g.me, FREE.name, Zone::Battlefield);
    let decision = g.current();
    assert!(super::cast::index_of(&decision, cast(spell)).is_none());
    g.pick(Opt::Cast {
        slot: spell,
        face: FaceIx::FRONT,
        costs: Castings::FREE,
    });
    assert_eq!(g.current().kind, DecisionKind::Priority);
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
}
