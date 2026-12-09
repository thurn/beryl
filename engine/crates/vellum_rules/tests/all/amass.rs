//! Amass chooses among existing Armies and creates the token before putting counters on it.

use vellum_card::prelude::*;
use vellum_card::{Subject, SubtypeWords};

use super::LAND;
use super::cast::Game;
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile};

const fn army_face(subtypes: Subtypes, size: i8, keywords: Keywords) -> Face {
    Face {
        types: Types::CREATURE,
        colors: Colors::BLACK,
        subtypes: SubtypeWords::new(subtypes),
        power: Some(size),
        toughness: Some(size),
        keywords,
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

static TOKEN: CardDef = card(
    "Test Orc Army Token",
    &[army_face(
        Subtypes::of(&[Subtype::Orc, Subtype::Army]),
        0,
        Keywords::NONE,
    )],
);
static CHANGELING: CardDef = card(
    "Test Changeling",
    &[army_face(
        Subtypes::every(Types::CREATURE),
        2,
        Keywords::CHANGELING,
    )],
);
static ORC_ARMY: CardDef = card(
    "Test Orc Army",
    &[army_face(
        Subtypes::of(&[Subtype::Orc, Subtype::Army]),
        1,
        Keywords::NONE,
    )],
);
static OTHER_ARMY: CardDef = card(
    "Test Other Army",
    &[army_face(
        Subtypes::of(&[Subtype::Zombie, Subtype::Army]),
        2,
        Keywords::NONE,
    )],
);

static SPELL: CardDef = card(
    "Test Amass",
    &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&amass(Army::new(Subtype::Orc, &TOKEN), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
)
.creating(&[&TOKEN]);

static OBSERVER: CardDef = card(
    "Test Zero Power Observer",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::triggered(&Trigger::of(
            TriggerEvent::Enters,
            Subject::A(Filter::All(&[
                creature_you_control(),
                Filter::PowerAtMost(0),
            ])),
        ))
        .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &SPELL,
    &CHANGELING,
    &ORC_ARMY,
    &OTHER_ARMY,
    &OBSERVER,
]);
const DECK: &Decklist = &[
    (32, "Test Land"),
    (2, "Test Amass"),
    (1, "Test Changeling"),
    (1, "Test Orc Army"),
    (1, "Test Other Army"),
    (1, "Test Zero Power Observer"),
];

fn cast_amass(g: &mut Game) {
    let slot = g.give(g.me, SPELL.name, Zone::Hand);
    g.pick(Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    });
    g.pass_both();
}

#[test]
fn amass_asks_which_army_gets_the_counter() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let changeling = g.give(g.me, CHANGELING.name, Zone::Battlefield);
    let orc = g.give(g.me, ORC_ARMY.name, Zone::Battlefield);
    let other = g.give(g.them, OTHER_ARMY.name, Zone::Battlefield);
    cast_amass(&mut g);

    let decision = g.decide();
    assert_eq!(decision.kind, DecisionKind::ChooseObject);
    assert_eq!(decision.len(), 2);
    g.pick_object(changeling);

    assert_eq!(g.s.counters_of(changeling, CounterKind::PlusOne), 1);
    assert_eq!(g.s.counters_of(orc, CounterKind::PlusOne), 0);
    assert_eq!(g.s.counters_of(other, CounterKind::PlusOne), 0);
    assert_eq!(g.s.battlefield().len(), 3);
}

#[test]
fn amass_creates_a_zero_power_token_and_adds_a_missing_subtype_to_an_existing_army() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.me, OBSERVER.name, Zone::Battlefield);
    cast_amass(&mut g);

    let token =
        g.s.battlefield()
            .iter()
            .copied()
            .find(|&slot| g.s.definition_name(&g.t, slot) == TOKEN.name)
            .expect("amass created the Army token");
    assert_eq!(g.s.power(&g.t, token), 1);
    assert_eq!(g.s.toughness(&g.t, token), 1);
    // The observer would have missed a token that entered with the counter.
    g.pass_both();
    assert_eq!(g.s.player(g.me).life(), 21);

    crate::facade::replacement::event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        token,
        Zone::Graveyard,
        crate::facade::replacement::event::Reason::Effect,
    )
    .unwrap();
    let other = g.give(g.me, OTHER_ARMY.name, Zone::Battlefield);
    cast_amass(&mut g);
    assert_eq!(g.s.counters_of(other, CounterKind::PlusOne), 1);
    for subtype in [Subtype::Army, Subtype::Orc, Subtype::Zombie] {
        assert!(g.s.has_subtype(&g.t, other, subtype));
    }
}
