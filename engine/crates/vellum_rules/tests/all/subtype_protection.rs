//! Protection from a creature type (CR 702.16a), as Warren-Scourge Elf's "protection from
//! Goblins": a Goblin can't block it, can't target it and deals it no damage, whether the
//! Goblin is a permanent, a spell or an ability's source. A player is no Goblin, so a spell
//! that is no Goblin targets it whoever controls Goblins; a creature that becomes a Goblin, or
//! a changeling, which is every creature type, is a Goblin source.

use vellum_card::effect::build::{permanents, target, this};
use vellum_card::{
    Ability, Amount, CardDef, Cost, Effect, Face, Keywords, LayerSpec, Modification, ObjectAbility,
    Protection, Recipients, SourceClass, Subtype, SubtypeWords, Subtypes, TargetKind, TargetSpec,
    Types,
};

use super::LAND;
use super::cast::{Game, cast, object_index};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Recipient;
use crate::facade::state::Zone;
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, DecisionKind, Opt, Profile};

const CREATURE: Filter = Filter::Types(Types::CREATURE);
const ANY_CREATURE: &[TargetSpec] = &[TargetSpec::one(TargetKind::Permanent, CREATURE)];
const GOBLIN: SubtypeWords = SubtypeWords::new(Subtypes::of(&[Subtype::Goblin]));

/// "Deals 2 damage to target creature."
static TO_TARGET: Effect = Effect::DealDamage {
    to: Recipients::Permanents(target()),
    amount: Amount::Fixed(2),
};

/// "This creature has protection from Goblins."
static FROM_GOBLINS: LayerSpec = LayerSpec {
    affected: this(),
    condition: None,
    modifications: &[Modification::AddProtection(Protection::From(
        SourceClass::Subtype(Subtype::Goblin),
    ))],
};

/// A creature card of the test pool.
macro_rules! creature {
    ($name:expr, $subtypes:expr, $keywords:expr, $abilities:expr $(,)?) => {
        vellum_card::definition::card(
            $name,
            &[Face {
                types: Types::CREATURE,
                subtypes: $subtypes,
                power: Some(2),
                toughness: Some(4),
                keywords: $keywords,
                abilities: $abilities,
                has_mana_cost: true,
                ..Face::EMPTY
            }],
        )
    };
}

/// A 2/4 with protection from Goblins.
static ELF: CardDef = creature!(
    "Test Scourge",
    SubtypeWords::NONE,
    Keywords::NONE,
    &[Ability::static_ability(&FROM_GOBLINS)],
);
/// A Goblin 2/4: "{0}: This creature deals 2 damage to target creature."
static GOBLIN_PINGER: CardDef = creature!(
    "Test Goblin",
    GOBLIN,
    Keywords::NONE,
    &[Ability::activated(Cost::NONE)
        .targeting(ANY_CREATURE)
        .effect(&TO_TARGET)],
);
/// A 2/4 with no creature type.
static BEAR: CardDef = creature!("Test Bear", SubtypeWords::NONE, Keywords::NONE, &[]);
/// A 2/4 with changeling: a face that prints every creature type, as the card store builds
/// one whose Oracle text has changeling.
static SHAPESHIFTER: CardDef = creature!(
    "Test Shapeshifter",
    SubtypeWords::new(Subtypes::every(Types::CREATURE)),
    Keywords::CHANGELING,
    &[],
);

/// A free instant: "Deals 2 damage to target creature."
static BOLT: CardDef = vellum_card::definition::card(
    "Test Bolt",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell().targeting(ANY_CREATURE).effect(&TO_TARGET)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
/// [`BOLT`], a Kindred Goblin instant: a Goblin source off the battlefield.
static GOBLIN_BOLT: CardDef = vellum_card::definition::card(
    "Test Goblin Bolt",
    &[Face {
        types: Types::INSTANT.union(Types::KINDRED),
        subtypes: GOBLIN,
        abilities: &[Ability::spell().targeting(ANY_CREATURE).effect(&TO_TARGET)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
/// Arcane Adaptation's effect, for Goblins: "Creatures you control are Goblins in addition to
/// their other creature types."
static ADAPTATION: CardDef = vellum_card::definition::card(
    "Test Adaptation",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: permanents(Filter::All(&[
                CREATURE,
                Filter::Whose(&vellum_card::Players::You),
            ])),
            condition: None,
            modifications: &[Modification::AddSubtype(Subtype::Goblin)],
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &ELF,
    &GOBLIN_PINGER,
    &BEAR,
    &SHAPESHIFTER,
    &BOLT,
    &GOBLIN_BOLT,
    &ADAPTATION,
]);

fn game() -> Game {
    let g = Game::with(
        &CARDS,
        &[
            (12, LAND.name),
            (1, ELF.name),
            (2, GOBLIN_PINGER.name),
            (2, BEAR.name),
            (1, SHAPESHIFTER.name),
            (2, BOLT.name),
            (2, GOBLIN_BOLT.name),
            (1, ADAPTATION.name),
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

/// The elf of the starting player's, attacking the other player, and whether `blocker` may
/// block it.
fn may_block_attacking_elf(g: &mut Game, elf: Slot, blocker: Slot) -> bool {
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    if !g.s.object(elf).is_attacking() {
        g.s.declare_attacker(g.s.permanent_at(elf).unwrap(), g.them);
    }
    crate::facade::combat::can_block(&g.s, &g.t, blocker, elf)
}

/// Deals 2 damage from `source` to the permanent `to` outside combat, as an effect does, and
/// returns how much was dealt.
fn deal(g: &mut Game, source: Slot, to: Slot) -> u8 {
    let to = Recipient::Permanent(g.s.object_ref(to));
    let source = g.s.object_ref(source);
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    crate::facade::combat::damage::deal(&mut game, source, to, 2, false).unwrap()
}

#[test]
fn a_goblin_cannot_block_it_and_a_creature_of_no_type_can() {
    let mut g = game();
    let elf = g.give(g.me, ELF.name, Zone::Battlefield);
    let goblin = g.give(g.them, GOBLIN_PINGER.name, Zone::Battlefield);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    assert!(!may_block_attacking_elf(&mut g, elf, goblin));
    assert!(may_block_attacking_elf(&mut g, elf, bear));
}

#[test]
fn damage_from_a_goblin_is_prevented() {
    let mut g = game();
    let elf = g.give(g.me, ELF.name, Zone::Battlefield);
    let goblin = g.give(g.them, GOBLIN_PINGER.name, Zone::Battlefield);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    assert_eq!(deal(&mut g, goblin, elf), 0);
    assert_eq!(deal(&mut g, bear, elf), 2);
    assert_eq!(g.s.object(elf).damage(), 2);
}

#[test]
fn a_goblins_ability_and_a_goblin_spell_cannot_target_it() {
    let mut g = game();
    let elf = g.give(g.them, ELF.name, Zone::Battlefield);
    let goblin = g.give(g.me, GOBLIN_PINGER.name, Zone::Battlefield);
    let spell = g.give(g.me, GOBLIN_BOLT.name, Zone::Hand);
    g.main(g.me);
    g.pick(Opt::Activate {
        slot: goblin,
        ability: ObjectAbility::own(0),
    });
    assert!(!offered(&mut g).contains(&elf));
    choose_target(&mut g, goblin);
    g.pass_both();
    // The Goblin is the only creature it could target, and it is a Goblin spell.
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    g.pick(cast(spell));
    assert!(!offered(&mut g).contains(&elf));
    choose_target(&mut g, bear);
    g.pass_both();
    assert_eq!(g.s.object(elf).damage(), 0);
}

#[test]
fn a_spell_that_is_no_goblin_targets_it_though_its_controller_controls_goblins() {
    let mut g = game();
    let elf = g.give(g.them, ELF.name, Zone::Battlefield);
    g.give(g.me, GOBLIN_PINGER.name, Zone::Battlefield);
    let bolt = g.give(g.me, BOLT.name, Zone::Hand);
    g.main(g.me);
    g.pick(cast(bolt));
    assert!(offered(&mut g).contains(&elf));
    choose_target(&mut g, elf);
    g.pass_both();
    assert_eq!(g.s.object(elf).damage(), 2);
}

#[test]
fn a_creature_that_becomes_a_goblin_is_a_goblin_source() {
    let mut g = game();
    let elf = g.give(g.me, ELF.name, Zone::Battlefield);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    assert!(may_block_attacking_elf(&mut g, elf, bear));
    g.give(g.them, ADAPTATION.name, Zone::Battlefield);
    assert!(!may_block_attacking_elf(&mut g, elf, bear));
    assert_eq!(deal(&mut g, bear, elf), 0);
}

#[test]
fn a_changeling_is_a_goblin_source() {
    let mut g = game();
    let elf = g.give(g.me, ELF.name, Zone::Battlefield);
    let shapeshifter = g.give(g.them, SHAPESHIFTER.name, Zone::Battlefield);
    assert!(!may_block_attacking_elf(&mut g, elf, shapeshifter));
    assert_eq!(deal(&mut g, shapeshifter, elf), 0);
}
