//! Craft (see CR 702.167a), with test-only cards: "[Cost], Exile this permanent, Exile
//! [materials] from among permanents you control and/or cards in your graveyard: Return this card
//! to the battlefield transformed under its owner's control. Activate only as a sorcery." The
//! materials stay exiled with the permanent the card returns as (see CR 702.167c), and the
//! ability finds its own card in exile (see CR 400.7j).

use vellum_card::definition::Shape;
use vellum_card::prelude::*;

use super::LAND;
use super::cast::{Game, index_of, object_index};
use crate::facade::bitboard::Bitboard;
use crate::facade::card::Purpose;
use crate::facade::state::ZoneKey;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile, Slot};
use vellum_kernel::ids::SlotId;

const fn creature(power: i8, toughness: i8) -> Face {
    Face {
        types: Types::CREATURE,
        power: Some(power),
        toughness: Some(toughness),
        ..Face::EMPTY
    }
}

/// "Craft with creature {1}".
const CRAFT: Ability = Ability::craft(Cost::of(
    mana("{1}"),
    &CostPart::craft(Chosen::materials(
        Filter::Types(Types::CREATURE),
        Measure::Count(1),
    )),
));

/// "{0}: You gain 1 life for each card exiled with this", which counts the cards used to craft
/// it (see CR 702.167c).
const COUNT_MATERIALS: Ability = Ability::activated(Cost::NONE).effect(&Effect::GainLife {
    player: Players::You,
    amount: Amount::Count(&Objects::ExiledWithThis),
});

/// A transforming artifact with craft, whose back face reads the materials.
static CRAFTER: CardDef = CardDef {
    name: "Test Crafter",
    shape: Shape::Transforming,
    faces: &[
        Face {
            types: Types::ARTIFACT,
            abilities: &[CRAFT],
            ..Face::EMPTY
        }
        .cost(mana("{1}")),
        Face {
            name: "Test Crafted",
            types: Types::ARTIFACT,
            abilities: &[COUNT_MATERIALS],
            ..Face::EMPTY
        },
    ],
    tokens: &[],
};

/// A transforming artifact creature with craft with creature: it is not its own material.
static CREATURE_CRAFTER: CardDef = CardDef {
    name: "Test Creature Crafter",
    shape: Shape::Transforming,
    faces: &[
        Face {
            types: Types::ARTIFACT.union(Types::CREATURE),
            abilities: &[CRAFT],
            ..creature(1, 1)
        }
        .cost(mana("{1}")),
        Face {
            name: "Test Crafted Creature",
            types: Types::ARTIFACT,
            ..Face::EMPTY
        },
    ],
    tokens: &[],
};

/// A single-faced artifact with craft, as a copy of a craft card that isn't double-faced is.
static FLAT_CRAFTER: CardDef = card(
    "Test Flat Crafter",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[CRAFT],
        ..Face::EMPTY
    }
    .cost(mana("{1}"))],
);

static BEAR: CardDef = card("Test Bear", &[creature(2, 2).cost(mana("{1}"))]);

/// "Counter target activated or triggered ability."
static STIFLE: CardDef = card(
    "Test Stifle",
    &[Face {
        types: Types::INSTANT,
        has_mana_cost: true,
        abilities: &[Ability::spell()
            .target(&TargetSpec::ability())
            .effect(&counter(target()))],
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &CRAFTER,
    &CREATURE_CRAFTER,
    &FLAT_CRAFTER,
    &BEAR,
    &STIFLE,
]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Crafter"),
    (1, "Test Creature Crafter"),
    (1, "Test Flat Crafter"),
    (2, "Test Bear"),
    (1, "Test Stifle"),
];

/// A game in `g.me`'s main phase, with a land to pay for craft and the craft card `name` on the
/// battlefield.
fn game(name: &str) -> (Game, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.main(g.me);
    g.give(g.me, LAND.name, Zone::Battlefield);
    let crafter = g.give(g.me, name, Zone::Battlefield);
    (g, crafter)
}

/// Whether the open decision offers activating an ability of the card in `slot`.
fn offers_activation(g: &mut Game, slot: Slot) -> bool {
    let d = g.current();
    d.kind == DecisionKind::Priority
        && (0..d.len()).any(|i| {
            matches!(d.candidates.option(Choice(i as u16)), Some(Opt::Activate { slot: s, .. }) if s == slot)
        })
}

/// Activates craft of the card in `slot` and pays for it with `material`, leaving the ability
/// on the stack. The objects the material decision offered, if one was asked.
fn activate(g: &mut Game, slot: Slot, material: Slot) -> Vec<Slot> {
    let d = g.current();
    let activate = (0..d.len() as u16)
        .map(Choice)
        .find(
            |&c| matches!(d.candidates.option(c), Some(Opt::Activate { slot: s, .. }) if s == slot),
        )
        .unwrap_or_else(|| panic!("craft is not offered in {d:?}"));
    g.choose(activate);
    let mut offered = Vec::new();
    while g.current().kind != DecisionKind::Priority {
        let d = g.current();
        if d.prompt.purpose == Purpose::ExileCost {
            offered = (0..d.len() as u16)
                .filter_map(|i| d.candidates.object(Choice(i)))
                .collect();
            let c = object_index(&d, material).expect("the material is offered");
            g.choose(c);
        } else {
            g.choose(Choice(0));
        }
    }
    assert_eq!(g.s.stack().len(), 1, "craft is on the stack");
    offered
}

fn zone(g: &Game, slot: Slot) -> Zone {
    g.s.object(slot).zone()
}

fn life(g: &Game) -> i64 {
    i64::from(g.s.player(g.me).life())
}

/// The back face's ability, "{0}: You gain 1 life for each card exiled with this", activated
/// and resolved. The life gained.
fn count_materials(g: &mut Game, crafted: Slot) -> i64 {
    let before = life(g);
    let d = g.current();
    let opt = (0..d.len() as u16)
        .map(Choice)
        .find(
            |&c| matches!(d.candidates.option(c), Some(Opt::Activate { slot: s, .. }) if s == crafted),
        )
        .expect("the back face's ability is offered");
    g.choose(opt);
    g.pass_both();
    life(g) - before
}

/// See CR 702.167a and CR 702.167b: a creature card in the graveyard is a material. The card
/// returns transformed, and its back face reads the material it was crafted with (see
/// CR 702.167c).
#[test]
fn craft_with_a_graveyard_card() {
    let (mut g, crafter) = game(CRAFTER.name);
    let material = g.give(g.me, BEAR.name, Zone::Graveyard);
    activate(&mut g, crafter, material);
    assert_eq!(zone(&g, crafter), Zone::Exile, "the cost exiled the card");
    assert_eq!(
        zone(&g, material),
        Zone::Exile,
        "the cost exiled the material"
    );
    g.pass_both();
    assert_eq!(zone(&g, crafter), Zone::Battlefield, "it returned");
    assert_eq!(g.s.object(crafter).face(), FaceIx::BACK, "transformed");
    assert_eq!(g.s.controller(crafter), g.me);
    assert_eq!(zone(&g, material), Zone::Exile);
    assert_eq!(
        count_materials(&mut g, crafter),
        1,
        "one card used to craft it"
    );
}

/// See CR 702.167a: a creature the player controls is a material too, and the choice is among
/// both zones together.
#[test]
fn craft_with_a_permanent() {
    let (mut g, crafter) = game(CRAFTER.name);
    let in_graveyard = g.give(g.me, BEAR.name, Zone::Graveyard);
    let material = g.give(g.me, BEAR.name, Zone::Battlefield);
    let offered = activate(&mut g, crafter, material);
    assert!(
        offered.contains(&in_graveyard) && offered.contains(&material),
        "{offered:?}"
    );
    assert_eq!(zone(&g, material), Zone::Exile);
    assert_eq!(zone(&g, in_graveyard), Zone::Graveyard);
    g.pass_both();
    assert_eq!(g.s.object(crafter).face(), FaceIx::BACK);
    assert_eq!(count_materials(&mut g, crafter), 1);
}

/// The opponent's creatures and the opponent's graveyard are not materials, and with no
/// material craft is not offered (see CR 118.3).
#[test]
fn craft_needs_a_material() {
    let (mut g, crafter) = game(CRAFTER.name);
    let them = g.them;
    g.give(them, BEAR.name, Zone::Battlefield);
    g.give(them, BEAR.name, Zone::Graveyard);
    assert!(!offers_activation(&mut g, crafter));
    g.give(g.me, BEAR.name, Zone::Graveyard);
    assert!(offers_activation(&mut g, crafter));
}

/// See CR 702.167a: "Exile this permanent, Exile [materials]": the craft permanent is not its own
/// material.
#[test]
fn craft_card_is_not_its_own_material() {
    let (mut g, crafter) = game(CREATURE_CRAFTER.name);
    assert!(!offers_activation(&mut g, crafter));
    let material = g.give(g.me, BEAR.name, Zone::Battlefield);
    assert!(offers_activation(&mut g, crafter));
    let offered = activate(&mut g, crafter, material);
    assert!(!offered.contains(&crafter), "{offered:?}");
}

/// See CR 702.167a: "Activate only as a sorcery."
#[test]
fn craft_is_offered_only_as_a_sorcery() {
    let (mut g, crafter) = game(CRAFTER.name);
    g.give(g.me, BEAR.name, Zone::Graveyard);
    assert!(offers_activation(&mut g, crafter));
    g.at(g.me, TurnStep::BeginningOfCombat);
    assert!(!offers_activation(&mut g, crafter));
    g.at(g.me, TurnStep::Upkeep);
    assert!(!offers_activation(&mut g, crafter));
    let them = g.them;
    g.at(them, TurnStep::PrecombatMain);
    let d = g.current();
    assert!(
        (0..d.len()).all(|i| !matches!(d.candidates.option(Choice(i as u16)), Some(Opt::Activate { slot: s, .. }) if s == crafter)),
        "{d:?}"
    );
}

/// The costs were paid, so countering the ability leaves the card and its material in exile
/// (see CR 701.6b).
#[test]
fn countering_craft_leaves_both_exiled() {
    let (mut g, crafter) = game(CRAFTER.name);
    let material = g.give(g.me, BEAR.name, Zone::Graveyard);
    let them = g.them;
    let stifle = g.give(them, STIFLE.name, Zone::Hand);
    activate(&mut g, crafter, material);
    // The active player passes, and the opponent casts Stifle at craft.
    let d = g.current();
    g.choose(index_of(&d, Opt::Pass).expect("priority offers passing"));
    g.pick(super::cast::cast(stifle));
    while !g.s.stack().is_empty() {
        g.pass_both();
    }
    assert_eq!(zone(&g, crafter), Zone::Exile);
    assert_eq!(zone(&g, material), Zone::Exile);
}

/// See CR 712.11a: "If a player is instructed to put a card that isn't a double-faced card onto
/// the battlefield transformed or converted, that card stays in its current zone."
#[test]
fn single_faced_craft_card_stays_in_exile() {
    let (mut g, crafter) = game(FLAT_CRAFTER.name);
    let material = g.give(g.me, BEAR.name, Zone::Graveyard);
    activate(&mut g, crafter, material);
    g.pass_both();
    assert_eq!(zone(&g, crafter), Zone::Exile);
    assert_eq!(zone(&g, material), Zone::Exile);
}

/// The material's link to the crafted permanent is game state that survives the state moving
/// to `Large`, as every memo does when a game outgrows `Small`.
#[test]
fn material_links_survive_widening() {
    let (mut g, crafter) = game(CRAFTER.name);
    let material = g.give(g.me, BEAR.name, Zone::Graveyard);
    activate(&mut g, crafter, material);
    g.pass_both();
    let link = vellum_kernel::memos::LinkKind::ExiledWith;
    let permanent = g.s.object_ref(crafter);
    assert_eq!(g.s.linked(link, permanent), Bitboard::single(material));
    let large = g.s.widen();
    let wide = (large.battlefield().iter().copied())
        .find(|slot| slot.index() == crafter.index())
        .expect("the crafted permanent");
    assert_eq!(large.linked(link, large.object_ref(wide)).count(), 1);
    assert_eq!(g.s.zone(ZoneKey::Of(g.me, Zone::Exile)).count(), 1);
}
