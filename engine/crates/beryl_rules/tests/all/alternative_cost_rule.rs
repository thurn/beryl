//! A rule change that lets players cast spells without paying their mana costs, as
//! Omniscience's "You may cast spells from your hand without paying their mana costs." It is an
//! alternative cost ([CR 118.9]): "An alternative cost is a cost listed in a spell's text, or
//! applied to it from another effect, that its controller may pay rather than paying the
//! spell's mana cost." So X is 0, cost increases and additional costs are still paid, and it is
//! never paid with another alternative cost.
//!
//! [CR 118.9]: https://yawgatog.com/resources/magic-rules/#R1189

use beryl_card::effect::build::{exile, permit_cast, sequence, those, top_of_library, you};
use beryl_card::{Amount, CastTerms, Duration, Effect, RuleChange, SpellCost};

use super::LAND;
use super::cast::{Game, cast, index_of};
use crate::facade::card::{
    Ability, CardDef, CastingOption, Castings, Face, FaceIx, ManaCost, Players, Types,
};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::table::Capability;
use crate::facade::{CardTable, Decklist, Opt, Profile};

/// "You may cast spells from your hand without paying their mana costs."
static FROM_HAND: RuleChange =
    RuleChange::cast_without_paying(Players::You, Filter::Any, Some(Zone::Hand));

static OMNI: CardDef = CardDef {
    name: "Test Omni",
    shape: beryl_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::new(7, [2, 0, 0, 0, 0, 0]),
        types: Types::ENCHANTMENT,
        abilities: &[Ability::rule_change(&FROM_HAND)],
        ..Face::EMPTY
    }],
};

/// "Spells cost {1} more to cast."
static TAX_RULE: RuleChange =
    RuleChange::spell_costs(Players::EachPlayer, Filter::Any, SpellCost::More(1));

static TAX: CardDef = CardDef {
    name: "Test Tax",
    shape: beryl_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&TAX_RULE)],
        ..Face::EMPTY
    }],
};

/// A creature of {W}, which the test's one land pays for.
static BEAR: CardDef = CardDef {
    name: "Test Bear",
    shape: beryl_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        ..Face::EMPTY
    }],
};

/// A creature of {5}{W}{W}, more than the test's one land pays for.
static GIANT: CardDef = CardDef {
    name: "Test Giant",
    shape: beryl_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::new(5, [2, 0, 0, 0, 0, 0]),
        types: Types::CREATURE,
        power: Some(7),
        toughness: Some(7),
        ..Face::EMPTY
    }],
};

/// A sorcery of {X}{W}: "Draw X cards."
static SURGE: CardDef = CardDef {
    name: "Test Surge",
    shape: beryl_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost {
            x: 1,
            ..ManaCost::new(0, [1, 0, 0, 0, 0, 0])
        },
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&Effect::Draw {
            player: Players::You,
            count: Amount::X,
        })],
        ..Face::EMPTY
    }],
};

/// A creature of {4}{W} with "Kicker {W}", an additional cost.
static KICKED: CardDef = CardDef {
    name: "Test Kicked",
    shape: beryl_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::new(4, [1, 0, 0, 0, 0, 0]),
        types: Types::CREATURE,
        power: Some(3),
        toughness: Some(3),
        casting: &[CastingOption::Kicker {
            cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
            min_x: 0,
        }],
        ..Face::EMPTY
    }],
};

/// A creature of {6} with "You may pay {W} rather than pay this spell's mana cost.", an
/// alternative cost of its own.
static AMBUSHER: CardDef = CardDef {
    name: "Test Ambusher",
    shape: beryl_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::generic(6),
        types: Types::CREATURE,
        power: Some(4),
        toughness: Some(4),
        casting: &[CastingOption::Alternative {
            condition: None,
            cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
            parts: &[],
        }],
        ..Face::EMPTY
    }],
};

/// "Exile the top card of your library. Until end of turn, you may cast that card.", paying
/// for it.
const LOOK_AHEAD: Effect = sequence(&[
    exile(top_of_library(&Players::You, 1)),
    permit_cast(you(), those(), Duration::EndOfTurn, CastTerms::PLAIN),
]);

/// A sorcery of {0} that exiles the top card and lets its caster cast it this turn.
static LOOKOUT: CardDef = CardDef {
    name: "Test Lookout",
    shape: beryl_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&LOOK_AHEAD)],
        ..Face::EMPTY
    }],
};

static CARDS: CardTable = CardTable::new(&[
    &LAND, &OMNI, &TAX, &BEAR, &GIANT, &SURGE, &KICKED, &AMBUSHER, &LOOKOUT,
]);
const DECK: &Decklist = &[
    (20, "Test Land"),
    (2, "Test Omni"),
    (2, "Test Tax"),
    (3, "Test Bear"),
    (3, "Test Giant"),
    (3, "Test Surge"),
    (3, "Test Kicked"),
    (3, "Test Ambusher"),
    (2, "Test Lookout"),
];

/// Casting `slot`'s front face with `costs`.
fn cast_with(slot: Slot, costs: Castings) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs,
    }
}

/// Casting `slot`'s front face without paying its mana cost, under the rule.
fn free(slot: Slot) -> Opt {
    cast_with(slot, Castings::FREE)
}

/// A game in the first player's precombat main phase in which they control the rule and
/// `lands` untapped lands, and those lands.
fn with_rule(lands: usize) -> (Game, Vec<Slot>) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.me, OMNI.name, Zone::Battlefield);
    let lands = (0..lands)
        .map(|_| g.give(g.me, LAND.name, Zone::Battlefield))
        .collect();
    (g, lands)
}

fn offered(g: &mut Game, opt: Opt) -> bool {
    index_of(&g.current(), opt).is_some()
}

#[test]
fn a_spell_in_hand_is_offered_free_and_paid() {
    let (mut g, lands) = with_rule(1);
    assert!(g.t.can(Capability::AlternativeCostRule));
    let bear = g.give(g.me, BEAR.name, Zone::Hand);
    assert!(offered(&mut g, cast(bear)));
    assert!(offered(&mut g, free(bear)));
    g.pick(free(bear));
    assert!(g.s.stack()[0].costs().is_free());
    g.pass_both();
    assert_eq!(g.s.object(bear).zone(), Zone::Battlefield);
    assert!(!g.s.object(lands[0]).is_tapped());
}

#[test]
fn only_the_free_way_is_offered_for_a_spell_too_dear_to_pay() {
    let (mut g, _) = with_rule(1);
    let giant = g.give(g.me, GIANT.name, Zone::Hand);
    assert!(!offered(&mut g, cast(giant)));
    g.pick(free(giant));
    g.pass_both();
    assert_eq!(g.s.object(giant).zone(), Zone::Battlefield);
}

#[test]
fn without_the_rule_no_free_way_is_offered() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.me, LAND.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Hand);
    assert!(offered(&mut g, cast(bear)));
    assert!(!offered(&mut g, free(bear)));
}

/// "From your hand": a card in a graveyard is not cast at all, and one an effect lets its
/// player cast from exile is cast only by paying for it.
#[test]
fn a_spell_elsewhere_than_the_hand_is_not_offered_free() {
    let (mut g, _) = with_rule(0);
    let buried = g.give(g.me, GIANT.name, Zone::Graveyard);
    assert!(!g.offers_cast(buried));
    let lookout = g.give(g.me, LOOKOUT.name, Zone::Hand);
    let exiled = g.on_top(g.me, BEAR.name);
    g.pick(free(lookout));
    g.pass_both();
    assert_eq!(g.s.object(exiled).zone(), Zone::Exile);
    assert!(!offered(&mut g, free(exiled)));
    g.give(g.me, LAND.name, Zone::Battlefield);
    assert!(offered(&mut g, cast(exiled)));
    assert!(!offered(&mut g, free(exiled)));
}

/// X is 0 for a spell cast without paying its mana cost (see CR 107.3b).
#[test]
fn x_is_zero_for_a_free_cast() {
    let (mut g, _) = with_rule(0);
    let surge = g.give(g.me, SURGE.name, Zone::Hand);
    let hand =
        g.s.zone(crate::facade::state::ZoneKey::Of(g.me, Zone::Hand))
            .count();
    g.pick(free(surge));
    assert_eq!(g.s.stack()[0].x, 0);
    g.pass_both();
    let after =
        g.s.zone(crate::facade::state::ZoneKey::Of(g.me, Zone::Hand))
            .count();
    assert_eq!(after, hand - 1, "X was zero, so the spell drew nothing");
}

/// A cost increase is added to the alternative cost (see CR 601.2f): with no land the free way
/// can't be paid, and with one it taps it.
#[test]
fn a_cost_increase_is_still_owed() {
    let (mut g, _) = with_rule(0);
    g.give(g.me, TAX.name, Zone::Battlefield);
    let giant = g.give(g.me, GIANT.name, Zone::Hand);
    assert!(!offered(&mut g, free(giant)));
    let land = g.give(g.me, LAND.name, Zone::Battlefield);
    g.pick(free(giant));
    assert!(g.s.object(land).is_tapped());
    g.pass_both();
    assert_eq!(g.s.object(giant).zone(), Zone::Battlefield);
}

/// An additional cost is paid with the alternative cost (see CR 601.2f).
#[test]
fn an_additional_cost_is_still_paid() {
    let (mut g, lands) = with_rule(1);
    let spell = g.give(g.me, KICKED.name, Zone::Hand);
    let kicker = Castings::only(0);
    assert!(offered(&mut g, free(spell)));
    g.pick(cast_with(spell, kicker.with_free()));
    assert!(g.s.object(lands[0]).is_tapped(), "the kicker cost {{W}}");
    assert_eq!(g.s.stack()[0].costs(), kicker.with_free());
}

/// The free way is never paid with the face's own alternative cost (see CR 118.9a): "Only one
/// alternative cost can be applied to any one spell as it's being cast."
#[test]
fn the_free_way_is_not_combined_with_another_alternative_cost() {
    let (mut g, _) = with_rule(1);
    let ambusher = g.give(g.me, AMBUSHER.name, Zone::Hand);
    let alternative = Castings::only(0);
    assert!(offered(&mut g, cast_with(ambusher, alternative)));
    assert!(offered(&mut g, free(ambusher)));
    assert!(!offered(
        &mut g,
        cast_with(ambusher, alternative.with_free())
    ));
}
