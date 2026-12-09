//! An effect that makes a permanent every creature type ([`Modification::AddEveryCreatureType`]),
//! as changeling makes a card (CR 702.73a): "“Changeling” means “This object is every creature
//! type.”"

use vellum_card::effect::build::modify;
use vellum_card::{
    Ability, Amount, BasicLandTypes, CardDef, Cost, Duration, Face, LayerSpec, Modification,
    ObjectAbility, Objects, Subtype, Supertypes, Types,
};

use super::LAND;
use super::cast::Game;
use crate::facade::filter::Filter;
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::{TurnStep, Zone};
use crate::facade::{CardTable, Choice, DecisionKind, Opt, Profile};

static TWO: Amount = Amount::Fixed(2);

/// A land like Mutavault, its cost left out: "This land becomes a 2/2 creature with all
/// creature types until end of turn. It's still a land."
static VAULT: CardDef = CardDef {
    name: "Test Vault",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::activated(Cost::NONE).effect(&modify(
            Objects::This,
            &[
                Modification::AddTypes(Types::CREATURE),
                Modification::SetBasePt(&TWO, &TWO),
                Modification::AddEveryCreatureType,
            ],
            Duration::EndOfTurn,
        ))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A lord: "Merfolk get +1/+1."
static LORD: CardDef = CardDef {
    name: "Test Lord",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::Subtype(Subtype::Merfolk),
            },
            condition: None,
            modifications: &[Modification::ModifyPt(1, 1)],
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Nonbasic lands are Mountains."
static MOON: CardDef = CardDef {
    name: "Test Moon",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::All(&[
                    Filter::Types(Types::LAND),
                    Filter::Not(&Filter::Supertypes(Supertypes::BASIC)),
                ]),
            },
            condition: None,
            modifications: &[Modification::SetLandTypes(BasicLandTypes::MOUNTAIN)],
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// As Maskwood Nexus says of more than permanents: "Permanents are every creature type."
static NEXUS: CardDef = CardDef {
    name: "Test Nexus",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::Any,
            },
            condition: None,
            modifications: &[Modification::AddEveryCreatureType],
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &VAULT, &LORD, &MOON, &NEXUS]);

fn game() -> Game {
    Game::with(
        &CARDS,
        &[
            (14, LAND.name),
            (2, VAULT.name),
            (2, LORD.name),
            (1, MOON.name),
            (1, NEXUS.name),
        ],
        Profile::EXACT,
    )
}

/// Passes until it is `active`'s turn, in `step`, with priority and an empty stack.
fn advance(g: &mut Game, active: Seat, step: TurnStep) {
    loop {
        let d = g.decide();
        if g.s.turn().active() == active
            && g.s.turn().step() == step
            && g.s.stack().is_empty()
            && d.kind == DecisionKind::Priority
        {
            return;
        }
        if d.kind == DecisionKind::Priority {
            g.pick(Opt::Pass);
        } else {
            g.choose(Choice(0));
        }
    }
}

/// Activates the vault's ability and lets it resolve.
fn animate(g: &mut Game, vault: Slot) {
    g.pick(Opt::Activate {
        slot: vault,
        ability: ObjectAbility::own(0),
    });
    g.pass_both();
}

fn is(g: &Game, slot: Slot, subtype: Subtype) -> bool {
    g.s.derived(slot).subtypes.contains(g.t.subtypes(), subtype)
}

fn size(g: &Game, slot: Slot) -> (i8, i8) {
    (g.s.derived(slot).power, g.s.derived(slot).toughness)
}

#[test]
fn a_land_made_every_creature_type_is_a_land_creature_a_lord_finds() {
    let mut g = game();
    let vault = g.give(g.me, VAULT.name, Zone::Battlefield);
    g.give(g.me, LORD.name, Zone::Battlefield);
    g.decide();
    assert!(!is(&g, vault, Subtype::Merfolk));

    animate(&mut g, vault);
    let types = g.s.derived(vault).types;
    assert!(
        types.contains(Types::LAND.union(Types::CREATURE)),
        "{types:?}"
    );
    // The type the lord names, which the game numbers, and two no card of it names.
    for subtype in [Subtype::Merfolk, Subtype::Elf, Subtype::TimeLord] {
        assert!(is(&g, vault, subtype), "{subtype:?}");
    }
    assert!(!is(&g, vault, Subtype::Mountain));
    assert_eq!(size(&g, vault), (3, 3), "2/2, and +1/+1 from the lord");
}

#[test]
fn every_creature_type_for_a_turn_ends_at_cleanup() {
    let mut g = game();
    let vault = g.give(g.me, VAULT.name, Zone::Battlefield);
    animate(&mut g, vault);
    assert!(is(&g, vault, Subtype::Merfolk));

    let them = g.them;
    advance(&mut g, them, TurnStep::Upkeep);
    assert_eq!(g.s.derived(vault).types, Types::LAND);
    assert!(!is(&g, vault, Subtype::Merfolk));
    assert!(g.s.effects().is_empty());
}

/// An effect that sets its land type later (CR 305.7) takes the land's rules text and land
/// types, but not the creature types of an effect already begun: they belong to its card type
/// creature, which it keeps.
#[test]
fn a_land_made_a_mountain_keeps_the_creature_effect_already_begun() {
    let mut g = game();
    let vault = g.give(g.me, VAULT.name, Zone::Battlefield);
    animate(&mut g, vault);
    g.give(g.them, MOON.name, Zone::Battlefield);
    g.decide();

    assert!(g.s.derived(vault).types.contains(Types::CREATURE));
    assert!(is(&g, vault, Subtype::Mountain));
    assert!(is(&g, vault, Subtype::Merfolk));
    assert_eq!(size(&g, vault), (2, 2));
}

/// CR 205.3d: "An object can’t gain a subtype that doesn’t correspond to one of that object’s
/// types." Only the creatures among the permanents become every creature type.
#[test]
fn only_a_creature_becomes_every_creature_type() {
    let mut g = game();
    let land = g.give(g.me, LAND.name, Zone::Battlefield);
    let vault = g.give(g.me, VAULT.name, Zone::Battlefield);
    g.give(g.me, NEXUS.name, Zone::Battlefield);
    g.decide();
    assert!(!is(&g, land, Subtype::Merfolk));
    assert!(!is(&g, vault, Subtype::Merfolk));

    animate(&mut g, vault);
    assert!(is(&g, vault, Subtype::Merfolk));
    assert!(!is(&g, land, Subtype::Merfolk));
}
