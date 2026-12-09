//! Zone-based casting and battlefield entry restrictions.

use vellum_card::effect::build::{onto_battlefield_under, put_onto_battlefield, target, you};
use vellum_card::{CounterKind, Governed, PutOnto, RuleChange, TargetSpec, When, ZoneSet};

use super::LAND;
use super::cast::{Game, cast, index_of};
use crate::facade::card::{
    Ability, CardDef, CastingOption, Castings, Face, FaceIx, ManaCost, Players, Types,
};
use crate::facade::filter::Filter;
use crate::facade::replacement::event::{self, Reason, Sink};
use crate::facade::state::Zone;
use crate::facade::{CardTable, Decklist, Opt, Profile};

const ZONES: ZoneSet = ZoneSet::GRAVEYARD.union(ZoneSet::of(Zone::Library));

pub(super) static LOCK: CardDef = vellum_card::card(
    "Test Zone Lock",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT)
        .abilities(&[
            Ability::rule_change(&RuleChange {
                players: Players::EachPlayer,
                what: Governed::CastFromZone {
                    zones: ZONES,
                    spells: Filter::Any,
                },
                when: When::Never,
            }),
            Ability::rule_change(&RuleChange {
                players: Players::EachPlayer,
                what: Governed::EnterFromZone {
                    objects: Filter::Types(Types::CREATURE),
                    from: ZONES,
                },
                when: When::Never,
            }),
        ])],
);

static FLASHBACK: CardDef = vellum_card::card(
    "Test Zone Flashback",
    &[Face {
        types: Types::SORCERY,
        cost: ManaCost::generic(1),
        casting: &[CastingOption::Flashback {
            cost: ManaCost::generic(1),
            parts: &[],
        }],
        abilities: &[Ability::spell()],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static ESCAPE: CardDef = vellum_card::card(
    "Test Zone Escape",
    &[Face {
        types: Types::SORCERY,
        cost: ManaCost::generic(1),
        casting: &[CastingOption::Escape {
            cost: ManaCost::generic(1),
            parts: &[],
        }],
        abilities: &[Ability::spell(), Ability::escape()],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static LAND_CREATURE: CardDef = vellum_card::card(
    "Test Land Creature",
    &[Face {
        types: Types::LAND.union(Types::CREATURE),
        power: Some(1),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static ENCHANTMENT: CardDef = vellum_card::card(
    "Test Zone Enchantment",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)],
);

static PERSIST: CardDef = vellum_card::card(
    "Test Persist",
    &[Face::EMPTY
        .types(Types::SORCERY)
        .cost(ManaCost::generic(1))
        .abilities(&[Ability::spell()
            .target(&TargetSpec::graveyard_card(Filter::Types(Types::CREATURE)))
            .effect(&put_onto_battlefield(&PutOnto {
                counters: Some((CounterKind::MinusOne, 1)),
                ..onto_battlefield_under(target(), you())
            }))])],
);

static GRAVEYARD_LANDS: CardDef = vellum_card::card(
    "Test Graveyard Land Permission",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT)
        .abilities(&[Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::PlayLandsFrom(Zone::Graveyard),
            when: When::AsUsual,
        })])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &LOCK,
    &FLASHBACK,
    &ESCAPE,
    &LAND_CREATURE,
    &ENCHANTMENT,
    &PERSIST,
    &GRAVEYARD_LANDS,
]);

const DECK: &Decklist = &[
    (30, LAND.name),
    (4, LOCK.name),
    (2, FLASHBACK.name),
    (2, ESCAPE.name),
    (4, LAND_CREATURE.name),
    (4, ENCHANTMENT.name),
    (1, PERSIST.name),
    (1, GRAVEYARD_LANDS.name),
];

#[test]
fn graveyard_permissions_cannot_override_a_cast_prohibition() {
    for blocked in [false, true] {
        let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
        if blocked {
            g.give(g.them, LOCK.name, Zone::Battlefield);
        }
        g.give(g.me, LAND.name, Zone::Battlefield);
        let flashback = g.give(g.me, FLASHBACK.name, Zone::Graveyard);
        let escape = g.give(g.me, ESCAPE.name, Zone::Graveyard);
        let decision = g.current();
        let offered = crate::facade::casting::castable_from_graveyard(&g.s, &g.t, g.me);
        for slot in [flashback, escape] {
            assert_eq!(offered.contains(slot), !blocked);
            let cast = Opt::Cast {
                slot,
                face: FaceIx::FRONT,
                costs: Castings::only(0),
            };
            assert_eq!(index_of(&decision, cast).is_some(), !blocked);
        }
    }
}

#[test]
fn a_prohibited_entry_leaves_the_card_in_its_original_zone() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.them, LOCK.name, Zone::Battlefield);
    let _ = g.current();
    for (name, from, expected) in [
        (LAND_CREATURE.name, Zone::Library, Zone::Library),
        (LAND_CREATURE.name, Zone::Graveyard, Zone::Graveyard),
        (LAND_CREATURE.name, Zone::Hand, Zone::Battlefield),
        (LAND_CREATURE.name, Zone::Exile, Zone::Battlefield),
        (LAND.name, Zone::Library, Zone::Battlefield),
        (LOCK.name, Zone::Graveyard, Zone::Battlefield),
        (ENCHANTMENT.name, Zone::Graveyard, Zone::Battlefield),
    ] {
        let slot = if from == Zone::Library {
            g.on_top(g.me, name)
        } else {
            g.give(g.me, name, from)
        };
        let before = g.s.object_ref(slot);
        let mut events = Sink::recording();
        event::move_one(
            &mut g.s,
            &g.t,
            &mut events,
            slot,
            Zone::Battlefield,
            Reason::Effect,
        )
        .unwrap();
        assert_eq!(g.s.object(slot).zone(), expected);
        if expected == from {
            assert_eq!(g.s.object_ref(slot), before);
            assert!(events.events().is_empty());
        }
    }
}

#[test]
fn a_prohibited_return_with_a_counter_leaves_the_target_untouched() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.them, LOCK.name, Zone::Battlefield);
    g.give(g.me, LAND.name, Zone::Battlefield);
    let creature = g.give(g.me, LAND_CREATURE.name, Zone::Graveyard);
    let before = g.s.object_ref(creature);
    let spell = g.give(g.me, PERSIST.name, Zone::Hand);

    g.pick(cast(spell));
    g.pass_both();

    assert!(g.s.stack().is_empty());
    assert_eq!(g.s.object(creature).zone(), Zone::Graveyard);
    assert_eq!(g.s.object_ref(creature), before);
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
}

#[test]
fn a_graveyard_land_play_is_subject_to_entry_prohibitions() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.them, LOCK.name, Zone::Battlefield);
    g.give(g.me, GRAVEYARD_LANDS.name, Zone::Battlefield);
    let land = g.give(g.me, LAND.name, Zone::Graveyard);
    let creature = g.give(g.me, LAND_CREATURE.name, Zone::Graveyard);

    let decision = g.current();
    let visible = crate::facade::casting::castable_from_graveyard(&g.s, &g.t, g.me);
    assert!(index_of(&decision, Opt::PlayLand(land)).is_some());
    assert!(index_of(&decision, Opt::PlayLand(creature)).is_none());
    assert!(visible.contains(land));
    assert!(!visible.contains(creature));

    g.pick(Opt::PlayLand(land));
    assert_eq!(g.s.object(land).zone(), Zone::Battlefield);
    assert_eq!(g.s.object(creature).zone(), Zone::Graveyard);
}
