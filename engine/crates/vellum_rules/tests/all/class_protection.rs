//! Protection from a class of source (CR 702.16a): from spells that are one or more colors, as
//! Emrakul, the Aeons Torn has, and from creatures, as Beloved Chaplain has. A colored spell is
//! the only colored source the first stops; the second stops every creature.

use vellum_card::effect::build::{modify, permanents, target, this};
use vellum_card::{
    Ability, Amount, CardDef, Colors, Cost, Duration, Effect, Face, LayerSpec, Modification,
    ObjectAbility, Protection, Recipients, SourceClass, Subtype, SubtypeWords, Subtypes,
    TargetKind, TargetSpec, Types,
};
use vellum_kernel::format::Format;

use super::LAND;
use super::cast::{Game, cast, object_index};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, DecisionKind, GameTable, Opt, Profile};
use vellum_kernel::static_ability::Unapplied;
use vellum_kernel::table::TableError;

const CREATURE: Filter = Filter::Types(Types::CREATURE);
const ANY_CREATURE: &[TargetSpec] = &[TargetSpec::one(TargetKind::Permanent, CREATURE)];

/// "Deals 2 damage to target creature."
static TO_TARGET: Effect = Effect::DealDamage {
    to: Recipients::Permanents(target()),
    amount: Amount::Fixed(2),
};

/// "Deals 1 damage to each creature."
static TO_EACH: Effect = Effect::DealDamage {
    to: Recipients::Permanents(permanents(CREATURE)),
    amount: Amount::Fixed(1),
};

/// "This creature has protection from [class]."
const fn protected(class: SourceClass) -> LayerSpec {
    LayerSpec {
        affected: this(),
        condition: None,
        modifications: match class {
            SourceClass::ColoredSpells => &[Modification::AddProtection(Protection::From(
                SourceClass::ColoredSpells,
            ))],
            _ => &[Modification::AddProtection(Protection::From(
                SourceClass::Creatures,
            ))],
        },
    }
}

static FROM_COLORED_SPELLS: LayerSpec = protected(SourceClass::ColoredSpells);
static FROM_CREATURES: LayerSpec = protected(SourceClass::Creatures);

/// A colorless 2/4 with protection from spells that are one or more colors.
static WARDEN: CardDef = CardDef {
    name: "Test Warden",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(4),
        abilities: &[Ability::static_ability(&FROM_COLORED_SPELLS)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A white 2/4 with protection from creatures.
static CHAPLAIN: CardDef = CardDef {
    name: "Test Chaplain",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        colors: Colors::WHITE,
        power: Some(2),
        toughness: Some(4),
        abilities: &[Ability::static_ability(&FROM_CREATURES)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free red instant: "Deals 2 damage to target creature."
static RED_BOLT: CardDef = CardDef {
    name: "Test Red Bolt",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        colors: Colors::RED,
        abilities: &[Ability::spell().targeting(ANY_CREATURE).effect(&TO_TARGET)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// [`RED_BOLT`], colorless.
static GREY_BOLT: CardDef = CardDef {
    name: "Test Grey Bolt",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell().targeting(ANY_CREATURE).effect(&TO_TARGET)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free red sorcery: "Deals 1 damage to each creature."
static RED_SWEEP: CardDef = CardDef {
    name: "Test Red Sweep",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        colors: Colors::RED,
        abilities: &[Ability::spell().effect(&TO_EACH)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A red 1/1: "{0}: This creature deals 2 damage to target creature." and "{0}: This creature
/// deals 1 damage to each creature."
static PINGER: CardDef = CardDef {
    name: "Test Pinger",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        colors: Colors::RED,
        power: Some(1),
        toughness: Some(1),
        abilities: &[
            Ability::activated(Cost::NONE)
                .targeting(ANY_CREATURE)
                .effect(&TO_TARGET),
            Ability::activated(Cost::NONE).effect(&TO_EACH),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A red Aura with "Enchant creature".
static RED_AURA: CardDef = CardDef {
    name: "Test Red Aura",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        colors: Colors::RED,
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Aura])),
        abilities: &[Ability::spell().targeting(ANY_CREATURE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[
    &LAND, &WARDEN, &CHAPLAIN, &RED_BOLT, &GREY_BOLT, &RED_SWEEP, &PINGER, &RED_AURA,
]);

fn game() -> Game {
    let g = Game::with(
        &CARDS,
        &[
            (12, LAND.name),
            (1, WARDEN.name),
            (1, CHAPLAIN.name),
            (2, RED_BOLT.name),
            (2, GREY_BOLT.name),
            (1, RED_SWEEP.name),
            (2, PINGER.name),
            (1, RED_AURA.name),
        ],
        Profile::EXACT,
    );
    assert!(g.t.can(Capability::ClassProtection));
    g
}

/// The objects the open decision offers.
fn offered(g: &mut Game) -> Vec<Slot> {
    let d = g.current();
    (0..d.len())
        .filter_map(|i| d.candidates.object(Choice(i as u16)))
        .collect()
}

/// Answers every decision with `at` where it is offered, else the first option, until the
/// player with priority could pass.
fn choose_target(g: &mut Game, at: Slot) {
    loop {
        let d = g.current();
        if d.kind == DecisionKind::Priority {
            return;
        }
        g.choose(object_index(&d, at).unwrap_or(Choice(0)));
    }
}

/// Resolves the top of the stack.
fn resolve(g: &mut Game) {
    g.pass_both();
}

#[test]
fn a_colored_spell_cannot_target_it_and_a_colorless_one_can() {
    let mut g = game();
    let warden = g.give(g.them, WARDEN.name, Zone::Battlefield);
    let red = g.give(g.me, RED_BOLT.name, Zone::Hand);
    let grey = g.give(g.me, GREY_BOLT.name, Zone::Hand);

    // The warden is the only creature: the red spell has no legal target.
    assert!(!g.offers_cast(red));

    // The colorless spell can: the warden is its only target, chosen for it.
    g.pick(cast(grey));
    choose_target(&mut g, warden);
    resolve(&mut g);
    assert_eq!(g.s.object(warden).damage(), 2);
}

#[test]
fn a_colored_permanents_ability_can_target_it_and_deal_damage() {
    let mut g = game();
    let warden = g.give(g.them, WARDEN.name, Zone::Battlefield);
    let pinger = g.give(g.me, PINGER.name, Zone::Battlefield);

    g.pick(Opt::Activate {
        slot: pinger,
        ability: ObjectAbility::own(0),
    });
    assert!(offered(&mut g).contains(&warden));
    choose_target(&mut g, warden);
    resolve(&mut g);
    assert_eq!(g.s.object(warden).damage(), 2);
}

#[test]
fn damage_from_a_colored_spell_is_prevented() {
    let mut g = game();
    let warden = g.give(g.them, WARDEN.name, Zone::Battlefield);
    let pinger = g.give(g.me, PINGER.name, Zone::Battlefield);
    let sweep = g.give(g.me, RED_SWEEP.name, Zone::Hand);

    g.pick(cast(sweep));
    resolve(&mut g);
    assert_eq!(
        g.s.object(warden).damage(),
        0,
        "the spell's damage is prevented"
    );
    assert_eq!(g.s.object(pinger).damage(), 1, "the pinger's is dealt");
}

#[test]
fn a_colored_creature_can_block_it_and_a_colored_aura_can_enchant_it() {
    let mut g = game();
    let warden = g.give(g.me, WARDEN.name, Zone::Battlefield);
    let pinger = g.give(g.them, PINGER.name, Zone::Battlefield);
    let aura = g.give(g.them, RED_AURA.name, Zone::Battlefield);
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    g.s.declare_attacker(g.s.permanent_at(warden).unwrap(), g.them);

    assert!(crate::facade::combat::can_block(&g.s, &g.t, pinger, warden));
    assert!(crate::facade::actions::attach::may_enchant(
        &g.s, &g.t, aura, warden
    ));
}

#[test]
fn protection_from_creatures_stops_their_blocks_and_their_damage() {
    let mut g = game();
    let chaplain = g.give(g.me, CHAPLAIN.name, Zone::Battlefield);
    let pinger = g.give(g.them, PINGER.name, Zone::Battlefield);
    let mine = g.give(g.me, PINGER.name, Zone::Battlefield);
    let sweep = g.give(g.me, RED_SWEEP.name, Zone::Hand);
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    g.s.declare_attacker(g.s.permanent_at(chaplain).unwrap(), g.them);
    assert!(!crate::facade::combat::can_block(
        &g.s, &g.t, pinger, chaplain
    ));

    // A creature's ability can't target it, and the damage it deals each creature is
    // prevented; a red sorcery is no creature, and its damage is dealt.
    g.pick(Opt::Activate {
        slot: mine,
        ability: ObjectAbility::own(0),
    });
    assert!(!offered(&mut g).contains(&chaplain));
    choose_target(&mut g, pinger);
    resolve(&mut g);
    g.pick(Opt::Activate {
        slot: mine,
        ability: ObjectAbility::own(1),
    });
    resolve(&mut g);
    assert_eq!(g.s.object(chaplain).damage(), 0);
    g.pick(cast(sweep));
    resolve(&mut g);
    assert_eq!(g.s.object(chaplain).damage(), 1);
}

/// "Target creature gains protection from creatures until end of turn."
static SHELTER: CardDef = CardDef {
    name: "Test Shelter",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell().targeting(ANY_CREATURE).effect(&modify(
            target(),
            &[Modification::AddProtection(Protection::From(
                SourceClass::Creatures,
            ))],
            Duration::EndOfTurn,
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Other creatures you control have protection from creatures."
static BANNER: CardDef = CardDef {
    name: "Test Banner",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: vellum_card::Objects::Other(&permanents(CREATURE)),
            condition: None,
            modifications: &[Modification::AddProtection(Protection::From(
                SourceClass::Creatures,
            ))],
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Target creature gains protection from Goblins until end of turn."
static GOBLIN_SHELTER: CardDef = CardDef {
    name: "Test Goblin Shelter",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell().targeting(ANY_CREATURE).effect(&modify(
            target(),
            &[Modification::AddProtection(Protection::From(
                SourceClass::Subtype(Subtype::Goblin),
            ))],
            Duration::EndOfTurn,
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static GIVERS: CardTable = CardTable::new(&[&LAND, &SHELTER, &BANNER, &GOBLIN_SHELTER]);

/// The layer results have no room for a class of protection, so the rules read it from the
/// face that prints it, and the card table refuses one given to anything else. Protection
/// from a creature type, as Warren-Scourge Elf prints, is such a class.
#[test]
fn a_table_refuses_a_granted_class_protection() {
    for card in [SHELTER.name, BANNER.name, GOBLIN_SHELTER.name] {
        let table = GameTable::new(
            Format::CONSTRUCTED,
            &GIVERS,
            [&[(1, card)], &[(1, LAND.name)]],
        );
        assert_eq!(
            table.err(),
            Some(TableError::Static {
                card,
                unapplied: Unapplied::ClassProtection
            })
        );
    }
}
