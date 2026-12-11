//! Bestow: a creature card cast as an Aura with enchant creature, which becomes the creature
//! again when it is unattached or its target is illegal, with test-only cards.

use vellum_card::effect::build::{destroy, target};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::card::{
    Ability, Amount, CardDef, CastingOption, Castings, Effect, Face, FaceIx, LayerSpec, ManaCost,
    Modification, Objects, SpecIx, TargetSpec, Types,
};
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Decklist, Opt, Profile};

/// "Bestow {1}{W}".
static BESTOW: [CastingOption; 1] = [CastingOption::Bestow(ManaCost::new(1, [1, 0, 0, 0, 0, 0]))];

/// "Enchanted creature gets +1/+1."
static PUMP: LayerSpec = LayerSpec {
    affected: Objects::AttachedTo,
    condition: None,
    modifications: &[Modification::ModifyPt(1, 1)],
};

/// A {W} 2/2 with bestow {1}{W} and "Enchanted creature gets +1/+1."
const SATYR_FACE: Face = Face {
    name: "Test Bestow Satyr",
    types: Types::CREATURE,
    cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
    power: Some(2),
    toughness: Some(2),
    casting: &BESTOW,
    abilities: &[Ability::static_ability(&PUMP)],
    has_mana_cost: true,
    ..Face::EMPTY
};

static SATYR: CardDef =
    vellum_card::card("Test Bestow Satyr", &[SATYR_FACE, SATYR_FACE.bestowed()]);

/// A vanilla 2/2 for the Satyr to enchant.
static BEAR: CardDef = vellum_card::card(
    "Test Bestow Bear",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Destroy target creature." For free.
static KILL: CardDef = vellum_card::card(
    "Test Bestow Kill",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&TargetSpec::creature())
            .effect(&destroy(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Copy target spell." For free.
static COPY: CardDef = vellum_card::card(
    "Test Bestow Copy",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&Effect::CopySpell {
                spells: Objects::Target(SpecIx::new(0)),
                count: Amount::Fixed(1),
                except: None,
                new_targets: false,
            })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &SATYR, &BEAR, &KILL, &COPY]);
const DECK: &Decklist = &[
    (30, LAND.name),
    (4, SATYR.name),
    (4, BEAR.name),
    (2, KILL.name),
    (2, COPY.name),
];

/// The bestow option, the only one the faces list.
const BESTOWED: Castings = Castings::only(0);

fn bestowed(slot: Slot) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::BESTOWED,
        costs: BESTOWED,
    }
}

/// My turn with two lands, a Bear on my battlefield and a Satyr in my hand.
fn game() -> (Game, Slot, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for _ in 0..2 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    let satyr = g.give(g.me, SATYR.name, Zone::Hand);
    (g, bear, satyr)
}

fn power(g: &Game, slot: Slot) -> i64 {
    i64::from(g.s.power(&g.t, slot))
}

#[test]
fn a_bestowed_satyr_is_an_aura_spell_that_enters_attached_and_gives_its_bonus() {
    let (mut g, bear, satyr) = game();
    assert!(g.offers_cast(satyr));
    let decision = g.current();
    let printed_bestowed = Opt::Cast {
        slot: satyr,
        face: FaceIx::FRONT,
        costs: BESTOWED,
    };
    assert!(super::cast::index_of(&decision, printed_bestowed).is_none());
    g.pick(bestowed(satyr));

    let entry = &g.s.stack()[0];
    assert_eq!(entry.face(), FaceIx::BESTOWED);
    assert_eq!(
        entry.targets.as_slice()[0].as_object().map(|r| r.slot),
        Some(bear)
    );
    let types = g.s.types(&g.t, satyr);
    assert!(types.contains(Types::ENCHANTMENT) && !types.contains(Types::CREATURE));
    // The bestow cost, {1}{W}, used both lands; the mana value is still the card's.
    assert_eq!(g.s.mana_value(&g.t, satyr), 1);

    g.pass_both();
    assert_eq!(g.s.object(satyr).zone(), Zone::Battlefield);
    assert_eq!(g.s.object(satyr).face(), FaceIx::BESTOWED);
    assert_eq!(g.s.object(satyr).attached_to(), Some(bear));
    assert!(!g.s.types(&g.t, satyr).contains(Types::CREATURE));
    assert_eq!(power(&g, bear), 3);
}

#[test]
fn a_satyr_cast_normally_is_a_creature() {
    let (mut g, bear, satyr) = game();
    g.pick(cast(satyr));
    g.pass_both();
    assert_eq!(g.s.object(satyr).face(), FaceIx::FRONT);
    assert_eq!(g.s.object(satyr).attached_to(), None);
    assert!(g.s.types(&g.t, satyr).contains(Types::CREATURE));
    assert_eq!(power(&g, bear), 2);
}

#[test]
fn when_the_enchanted_creature_leaves_the_satyr_becomes_a_creature_and_stays() {
    let (mut g, bear, satyr) = game();
    let kill = g.give(g.me, KILL.name, Zone::Hand);
    g.pick(bestowed(satyr));
    g.pass_both();
    // Controlled since the turn began, as if the Satyr had entered on an earlier turn.
    g.s.board().set_sick(satyr, false);

    g.pick(cast(kill));
    g.pass_both();
    assert_eq!(g.s.object(bear).zone(), Zone::Graveyard);
    let _ = g.current();
    g.decide();
    assert_eq!(g.s.object(satyr).zone(), Zone::Battlefield);
    assert_eq!(g.s.object(satyr).face(), FaceIx::FRONT);
    assert_eq!(g.s.object(satyr).attached_to(), None);
    assert!(g.s.types(&g.t, satyr).contains(Types::CREATURE));
    assert_eq!(power(&g, satyr), 2);
    // The same object, so it is no more summoning sick than it was.
    assert!(!g.s.object(satyr).is_summoning_sick());
}

#[test]
fn a_bestowed_satyr_whose_target_was_removed_resolves_as_a_creature() {
    let (mut g, bear, satyr) = game();
    let kill = g.give(g.me, KILL.name, Zone::Hand);
    g.pick(bestowed(satyr));
    // In response, the Bear is destroyed.
    g.pick(cast(kill));
    g.pass_both();
    assert_eq!(g.s.object(bear).zone(), Zone::Graveyard);

    g.pass_both();
    assert_eq!(g.s.object(satyr).zone(), Zone::Battlefield);
    assert_eq!(g.s.object(satyr).face(), FaceIx::FRONT);
    assert_eq!(g.s.object(satyr).attached_to(), None);
    assert!(g.s.types(&g.t, satyr).contains(Types::CREATURE));
    assert_eq!(power(&g, satyr), 2);
}

#[test]
fn a_copy_of_a_bestowed_spell_is_bestowed() {
    let (mut g, bear, satyr) = game();
    let copy = g.give(g.me, COPY.name, Zone::Hand);
    g.pick(bestowed(satyr));
    g.pick(cast(copy));
    g.pass_both();
    let copied = g.s.stack()[1];
    assert_eq!(copied.face(), FaceIx::BESTOWED);

    // The copy resolves first, as a bestowed Aura token on the Bear; then the Satyr.
    g.pass_both();
    g.pass_both();
    assert_eq!(g.s.object(satyr).attached_to(), Some(bear));
    assert_eq!(power(&g, bear), 4);
}
