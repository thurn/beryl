//! A God's "As long as your devotion to [color] is less than [n], this isn't a creature"
//! (`not_creature_below_devotion`): devotion in a static ability's condition, counted over the
//! mana costs of the permanents its controller controls after control-changing effects, each
//! cost after copy effects (CR 700.5a).

use vellum_card::effect::build::{modify, target};
use vellum_card::mana::{devotion_symbols, mana};
use vellum_card::prelude::not_creature_below_devotion;
use vellum_card::{
    Ability, CardDef, Colors, Duration, Effect, Face, Keywords, Modification, Objects, TargetKind,
    TargetSpec, Types,
};

use super::LAND;
use super::cast::Game;
use crate::facade::card::{FaceAbility, FaceIx};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{Reason, move_one};
use crate::facade::resolution::Resolution;
use crate::facade::state::{AbilityRef, CounterKind, StackEntry, StackItem, Target, Zone};
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile, TurnStep};

/// A red God: "As long as your devotion to red is less than five, this isn't a creature."
static GOD: CardDef = vellum_card::definition::card(
    "Test God",
    &[Face {
        types: Types::CREATURE.union(Types::ENCHANTMENT),
        power: Some(6),
        toughness: Some(5),
        keywords: Keywords::NONE,
        abilities: &[not_creature_below_devotion(Colors::RED, 5)],
        ..Face::EMPTY.cost(mana("{3}{R}"))
    }],
);
/// Two red symbols.
static SHRINE: CardDef = vellum_card::definition::card(
    "Test Shrine",
    &[Face::EMPTY.cost(mana("{R}{R}")).types(Types::ENCHANTMENT)],
);
/// A red and white hybrid symbol.
static HYBRID: CardDef = vellum_card::definition::card(
    "Test Hybrid",
    &[Face::EMPTY.cost(mana("{1}{R/W}")).types(Types::ENCHANTMENT)],
);
/// A red Phyrexian symbol.
static PHYREXIAN: CardDef = vellum_card::definition::card(
    "Test Phyrexian",
    &[Face::EMPTY.cost(mana("{R/P}")).types(Types::ARTIFACT)],
);
/// A blue permanent to copy another with.
static MIMIC: CardDef = vellum_card::definition::card(
    "Test Mimic",
    &[Face::EMPTY.cost(mana("{U}")).types(Types::ARTIFACT)],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &GOD, &SHRINE, &HYBRID, &PHYREXIAN, &MIMIC]);

const DECK: &Decklist = &[
    (20, LAND.name),
    (1, GOD.name),
    (2, SHRINE.name),
    (1, HYBRID.name),
    (1, PHYREXIAN.name),
    (1, MIMIC.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn mine(g: &mut Game, name: &str) -> Slot {
    g.give(g.me, name, Zone::Battlefield)
}

/// Whether the permanent or card in `slot` is a creature, with the layers refreshed.
fn is_creature(g: &mut Game, slot: Slot) -> bool {
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    g.s.types(&g.t, slot).contains(Types::CREATURE)
}

/// Resolves `effect`, with `targets`, as an ability of the permanent in `source`.
fn resolve(g: &mut Game, source: Slot, effect: &'static Effect, targets: &[Slot]) {
    static SPECS: [TargetSpec; 1] = [TargetSpec::one(TargetKind::Permanent, Filter::Any)];
    let ability: &'static Ability = Box::leak(Box::new(
        Ability::activated(vellum_card::Cost::NONE)
            .effect(effect)
            .targeting(&SPECS[..targets.len()]),
    ));
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    let source = g.s.object_ref(source);
    let mut entry = StackEntry::new(StackItem::Activated {
        of: AbilityRef {
            source: Some(source),
            card: g.s.copiable(source.slot).record(&g.t).0,
            face: FaceIx::default(),
            ability: FaceAbility::own(0),
            controller: g.s.controller(source.slot).into(),
        },
        modes: vellum_card::ModePicks::default(),
        paid: None,
    });
    for &slot in targets {
        let target = Target::object(vellum_card::SpecIx::new(0), g.s.object_ref(slot));
        entry.targets.push(target).unwrap();
    }
    let legal = crate::facade::stack::resolve::legal_targets(&g.s, &g.t, &entry, ability);
    let mut resolution = Resolution::new(entry, ability, legal, None);
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    let flow = crate::facade::interpret::resolve(&mut game, &mut resolution);
    crate::facade::interpret::finish(&mut game, flow).unwrap();
}

/// Passes priority until the active player declares attackers, and returns the creatures
/// that declaration offers.
fn offered_attackers(g: &mut Game) -> Vec<Slot> {
    loop {
        let d = g.decide();
        if d.kind == DecisionKind::Attacker {
            return (0..d.len() as u16)
                .filter_map(|c| match d.candidates.option(Choice(c)) {
                    Some(Opt::Attack { slot, .. }) => Some(slot),
                    _ => None,
                })
                .collect();
        }
        // A player with no creature that can attack declares none.
        if g.s.turn().step() >= TurnStep::DeclareBlockers {
            return Vec::new();
        }
        g.choose(Choice(0));
    }
}

#[test]
fn devotion_counts_the_gods_own_hybrid_and_phyrexian_symbols() {
    let mut g = game();
    let god = mine(&mut g, GOD.name);
    assert!(!is_creature(&mut g, god), "devotion 1");
    mine(&mut g, SHRINE.name);
    mine(&mut g, HYBRID.name);
    assert!(
        !is_creature(&mut g, god),
        "devotion 4: its own, two, and a hybrid"
    );
    mine(&mut g, PHYREXIAN.name);
    assert!(
        is_creature(&mut g, god),
        "devotion 5 with a Phyrexian symbol"
    );
}

#[test]
fn a_hybrid_symbol_counts_once_and_generic_mana_not_at_all() {
    let white_blue = Colors::WHITE.union(Colors::BLUE);
    assert_eq!(devotion_symbols(mana("{W/U}"), white_blue), 1);
    assert_eq!(devotion_symbols(mana("{W/U}"), Colors::BLUE), 1);
    assert_eq!(devotion_symbols(mana("{W}{U}"), white_blue), 2);
    assert_eq!(devotion_symbols(mana("{2}{W/P}"), Colors::WHITE), 1);
    assert_eq!(devotion_symbols(mana("{5}{C}"), Colors::EACH[0]), 0);
    assert_eq!(devotion_symbols(mana("{B/G}"), Colors::RED), 0);
}

#[test]
fn only_permanents_you_control_count_after_control_changes() {
    static STEAL: Effect = modify(target(), &[Modification::Control], Duration::Indefinite);
    let mut g = game();
    let god = mine(&mut g, GOD.name);
    mine(&mut g, SHRINE.name);
    let theirs = g.give(g.them, SHRINE.name, Zone::Battlefield);
    assert!(!is_creature(&mut g, god), "their Shrine counts for them");
    resolve(&mut g, god, &STEAL, &[theirs]);
    assert_eq!(g.s.controller(theirs), g.me);
    assert!(
        is_creature(&mut g, god),
        "devotion 5 with the Shrine gained"
    );
}

#[test]
fn a_copy_counts_the_mana_cost_it_copied() {
    static COPY: Effect = Effect::BecomeCopy {
        objects: Objects::This,
        of: target(),
        except: None,
    };
    let mut g = game();
    let god = mine(&mut g, GOD.name);
    let shrine = mine(&mut g, SHRINE.name);
    let mimic = mine(&mut g, MIMIC.name);
    assert!(!is_creature(&mut g, god), "devotion 3, the Mimic is blue");
    resolve(&mut g, mimic, &COPY, &[shrine]);
    assert!(
        is_creature(&mut g, god),
        "devotion 5 with the Mimic's copied {{R}}{{R}}"
    );
}

#[test]
fn a_god_is_a_creature_card_off_the_battlefield() {
    let mut g = game();
    let in_hand = g.give(g.me, GOD.name, Zone::Hand);
    assert!(is_creature(&mut g, in_hand));
}

#[test]
fn a_god_that_isnt_a_creature_keeps_its_counters() {
    let mut g = game();
    let god = mine(&mut g, GOD.name);
    g.s.board()
        .set_counters(god, CounterKind::PlusOne, 2)
        .unwrap();
    assert!(!is_creature(&mut g, god));
    assert_eq!(g.s.counters_of(god, CounterKind::PlusOne), 2);
    mine(&mut g, SHRINE.name);
    mine(&mut g, SHRINE.name);
    assert!(is_creature(&mut g, god));
    assert_eq!(g.s.derived(god).power, 8);
}

#[test]
fn a_god_that_became_a_creature_attacks_only_if_controlled_since_the_turn_began() {
    let mut g = game();
    let god = mine(&mut g, GOD.name);
    mine(&mut g, SHRINE.name);
    mine(&mut g, SHRINE.name);
    assert!(is_creature(&mut g, god));
    g.s.board().set_sick(god, true);
    assert!(
        !offered_attackers(&mut g).contains(&god),
        "it came under control this turn"
    );

    let mut g = game();
    let god = mine(&mut g, GOD.name);
    mine(&mut g, SHRINE.name);
    mine(&mut g, SHRINE.name);
    assert!(offered_attackers(&mut g).contains(&god));
}

#[test]
fn a_god_whose_devotion_drops_is_removed_from_combat() {
    let mut g = game();
    let god = mine(&mut g, GOD.name);
    mine(&mut g, SHRINE.name);
    let shrine = mine(&mut g, SHRINE.name);
    assert!(offered_attackers(&mut g).contains(&god));
    g.pick(Opt::Attack {
        slot: god,
        band: None,
    });
    // With no other creature, ending the declaration is the one answer left, taken at once.
    if g.current().kind == DecisionKind::Attacker {
        g.pick(Opt::Done);
    }
    assert!(g.s.object(god).is_attacking());
    move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        shrine,
        Zone::Graveyard,
        Reason::Destroy,
    )
    .unwrap();
    // The engine removes it as the game goes on, after the layers settle.
    g.decide();
    assert!(!is_creature(&mut g, god));
    assert!(
        !g.s.object(god).is_attacking(),
        "it stopped being a creature"
    );
}
