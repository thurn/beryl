//! Static rule changes to what a spell costs, tested directly with test-only cards
//! ([CR 601.2f]): "The total cost is the mana cost or
//! alternative cost (as determined in rule 601.2b), plus all additional costs and cost
//! increases, and minus all cost reductions."
//!
//! [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f

use vellum_card::definition::Shape;
use vellum_card::{
    CastingOption, Castings, ChosenKind, CostPart, FaceIx, ManaCost, Players, Replacement,
    RuleChange, SpellCost,
};

use crate::facade::card::{Ability, CardDef, Face, Types};
use crate::facade::filter::Filter;
use crate::facade::ids::Seat;
use crate::facade::state::{TurnStep, Zone};
use crate::facade::{
    CardTable, GameTable, Opt, Profile, State, continuous::layers, continuous::rule_change,
};
use vellum_kernel::format::Format;

use super::LAND;
use super::cast::{Game, cast, index_of};
use super::events::find;
use super::named::naming;

/// "Spells you cast cost {2} less to cast."
static DISCOUNT_RULE: RuleChange =
    RuleChange::spell_costs(Players::You, Filter::Any, SpellCost::Less(2));
/// "Instant spells your opponents cast cost {1} more to cast."
static TAX_RULE: RuleChange = RuleChange::spell_costs(
    Players::EachOpponent,
    Filter::Types(Types::INSTANT),
    SpellCost::More(1),
);

static DISCOUNT: CardDef = CardDef {
    name: "Test Discount",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&DISCOUNT_RULE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
static TAX: CardDef = CardDef {
    name: "Test Tax",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&TAX_RULE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "Each spell that would cost less than three mana to cast costs three mana to cast."
static FLOOR_RULE: RuleChange =
    RuleChange::spell_costs(Players::EachPlayer, Filter::Any, SpellCost::AtLeast(3));
static FLOOR: CardDef = CardDef {
    name: "Test Floor",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&FLOOR_RULE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
static CARDS: CardTable = CardTable::new(&[&LAND, &DISCOUNT, &TAX, &FLOOR]);

/// An instant and a sorcery, as faces a rule change is asked about.
static INSTANT: Face = Face {
    types: Types::INSTANT,
    has_mana_cost: true,
    ..Face::EMPTY
};
static SORCERY: Face = Face {
    types: Types::SORCERY,
    has_mana_cost: true,
    ..Face::EMPTY
};

/// A game in which P0 controls `card`, and the slot of a card of P0's library, "this" of the
/// spell whose cost is asked (the faces asked about have no abilities).
fn with_permanent_of(card: &'static str) -> (GameTable, State, vellum_kernel::Slot) {
    let deck: &[(u8, &str)] = &[(1, card), (9, "Test Land")];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    let permanent = find(&s, &t, Seat::P0, card);
    s.board().place(permanent, Zone::Battlefield).unwrap();
    layers::refresh(
        &mut s,
        &t,
        &mut crate::facade::replacement::event::Sink::off(),
    )
    .unwrap();
    let spell = find(&s, &t, Seat::P0, "Test Land");
    (t, s, spell)
}

/// {`generic`}{U}.
fn blue(generic: u64) -> ManaCost<u64> {
    ManaCost::new(0, [0, 1, 0, 0, 0, 0]).map_generic(|_| generic)
}

/// A reduction takes generic mana only, and never below none ([CR 601.2f]): "If the mana
/// component of the total cost is reduced to nothing by cost reduction effects, it is
/// considered to be {0}. It can't be reduced to less than {0}." It is for "you", the
/// controller of the permanent.
///
/// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
#[test]
fn a_reduction_takes_generic_mana_down_to_none() {
    let (t, s, spell) = with_permanent_of("Test Discount");
    let cost = |player, generic| {
        rule_change::spell_cost(&s, &t, player, spell, &SORCERY, 0, blue(generic)).unwrap()
    };
    assert_eq!(cost(Seat::P0, 3), blue(1));
    assert_eq!(cost(Seat::P0, 1), blue(0));
    assert_eq!(cost(Seat::P1, 3), blue(3));
}

/// An increase is for the players and the spells it names: here each opponent of the
/// permanent's controller, and instants.
#[test]
fn an_increase_is_for_the_players_and_spells_it_names() {
    let (t, s, spell) = with_permanent_of("Test Tax");
    let cost =
        |player, face| rule_change::spell_cost(&s, &t, player, spell, face, 0, blue(1)).unwrap();
    assert_eq!(cost(Seat::P1, &INSTANT), blue(2));
    assert_eq!(cost(Seat::P1, &SORCERY), blue(1));
    assert_eq!(cost(Seat::P0, &INSTANT), blue(1));
}

/// A floor counts the whole total, X at its value as the total already has it, and makes up
/// the difference in generic mana: a spell cast for no mana costs three, and one that costs
/// three or more already costs what it did.
#[test]
fn a_floor_makes_up_the_total_in_generic_mana() {
    let (t, s, spell) = with_permanent_of("Test Floor");
    let cost =
        |player, cost| rule_change::spell_cost(&s, &t, player, spell, &SORCERY, 0, cost).unwrap();
    assert_eq!(
        cost(Seat::P1, ManaCost::default()),
        ManaCost::generic(3).map_generic(u64::from)
    );
    assert_eq!(cost(Seat::P0, blue(0)), blue(2));
    assert_eq!(cost(Seat::P0, blue(2)), blue(2));
    assert_eq!(cost(Seat::P0, blue(4)), blue(4));
}

static NAMED_TAX_RULE: RuleChange = RuleChange::spell_costs(
    Players::EachPlayer,
    Filter::HasChosenName,
    SpellCost::More(3),
);
static NAMED_TAX: CardDef = vellum_card::definition::card(
    "Test Named Tax",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT)
        .abilities(&[
            Ability::replacing(&Replacement::choose_as_enters(ChosenKind::CardName)),
            Ability::rule_change(&NAMED_TAX_RULE),
        ])],
);

static NAMED_SPELL: CardDef = vellum_card::definition::card(
    "Test Named Spell",
    &[Face::EMPTY
        .types(Types::ARTIFACT)
        .cost(ManaCost::generic(1))],
);
static OTHER_SPELL: CardDef = vellum_card::definition::card(
    "Test Other Spell",
    &[Face::EMPTY
        .types(Types::ARTIFACT)
        .cost(ManaCost::generic(1))],
);
static ALTERNATIVE: CardDef = vellum_card::definition::card(
    "Test Alternative",
    &[Face::EMPTY
        .types(Types::ARTIFACT)
        .cost(ManaCost::generic(5))
        .casting(&[CastingOption::Alternative {
            condition: None,
            cost: ManaCost::NONE,
            parts: &[CostPart::Life(1)],
        }])],
);
const SPLIT: Shape = Shape::Split { fuse: false };
const HALF: Face = Face::EMPTY.types(Types::SORCERY).cost(ManaCost::generic(1));
static SPLIT_SPELL: CardDef = vellum_card::definition::card_with_shape(
    "Test Left // Test Right",
    SPLIT,
    &[
        Face {
            name: "Test Left",
            ..HALF
        }
        .for_shape(SPLIT, FaceIx::FRONT),
        Face {
            name: "Test Right",
            ..HALF
        }
        .for_shape(SPLIT, FaceIx::BACK),
    ],
);
static NAMED_CARDS: CardTable = CardTable::new(&[
    &LAND,
    &NAMED_TAX,
    &NAMED_SPELL,
    &OTHER_SPELL,
    &ALTERNATIVE,
    &SPLIT_SPELL,
]);

fn named_game() -> Game {
    let deck = &[
        (9, LAND.name),
        (9, NAMED_TAX.name),
        (1, NAMED_SPELL.name),
        (1, OTHER_SPELL.name),
        (1, ALTERNATIVE.name),
        (1, SPLIT_SPELL.name),
    ];
    let game = Game::with(&NAMED_CARDS, deck, Profile::EXACT);
    assert!(game.t.can(vellum_kernel::table::Capability::SameName));
    game
}

fn choose_tax_name(game: &mut Game, name: &str) {
    let tax = game.give(game.me, NAMED_TAX.name, Zone::Hand);
    game.pick(cast(tax));
    game.pass_both();
    let decision = game.current();
    game.choose(naming(&game.t, &decision, name));
}

#[test]
fn two_permanents_naming_a_spell_each_increase_its_cost() {
    let mut game = named_game();
    choose_tax_name(&mut game, NAMED_SPELL.name);
    let named = game.give(game.me, NAMED_SPELL.name, Zone::Hand);
    let other = game.give(game.me, OTHER_SPELL.name, Zone::Hand);
    let lands: Vec<_> = (0..4)
        .map(|_| game.give(game.me, LAND.name, Zone::Battlefield))
        .collect();
    assert!(game.offers_cast(named), "one tax makes the spell cost four");

    choose_tax_name(&mut game, NAMED_SPELL.name);
    assert!(
        !game.offers_cast(named),
        "two taxes make the spell cost seven"
    );
    assert!(game.offers_cast(other), "the other spell still costs one");

    let lands: Vec<_> = lands
        .into_iter()
        .chain((0..3).map(|_| game.give(game.me, LAND.name, Zone::Battlefield)))
        .collect();
    game.pick(cast(named));
    assert!(
        lands
            .into_iter()
            .all(|land| game.s.object(land).is_tapped())
    );
}

#[test]
fn a_named_split_half_does_not_change_the_other_halfs_cost() {
    let mut game = named_game();
    choose_tax_name(&mut game, "Test Right");
    let split = game.give(game.me, SPLIT_SPELL.name, Zone::Hand);
    let first = game.give(game.me, LAND.name, Zone::Battlefield);

    let back = Opt::Cast {
        slot: split,
        face: FaceIx::BACK,
        costs: Castings::NONE,
    };
    let priority = game.current();
    assert!(index_of(&priority, cast(split)).is_some());
    assert!(index_of(&priority, back).is_none());
    assert_eq!(vellum_rules::cost_in_hand(&game.s, &game.t, split), None);

    let lands: Vec<_> = std::iter::once(first)
        .chain((0..3).map(|_| game.give(game.me, LAND.name, Zone::Battlefield)))
        .collect();
    assert!(index_of(&game.current(), back).is_some());
    game.pick(back);
    assert!(
        lands
            .into_iter()
            .all(|land| game.s.object(land).is_tapped())
    );
}

#[test]
fn the_named_tax_adds_three_mana_to_an_alternative_cost() {
    let mut game = named_game();
    choose_tax_name(&mut game, ALTERNATIVE.name);
    let spell = game.give(game.me, ALTERNATIVE.name, Zone::Hand);
    let alternative = Opt::Cast {
        slot: spell,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };
    let first = game.give(game.me, LAND.name, Zone::Battlefield);
    let second = game.give(game.me, LAND.name, Zone::Battlefield);
    assert!(!game.offers_cast(spell));
    let third = game.give(game.me, LAND.name, Zone::Battlefield);
    assert!(index_of(&game.current(), alternative).is_some());
    game.pick(alternative);
    for land in [first, second, third] {
        assert!(game.s.object(land).is_tapped());
    }
}
