//! Integer division in continuous effects and resolving spells.

use vellum_card::prelude::*;
use vellum_kernel::{Number, format::Format};

use crate::facade::ids::Seat;
use crate::facade::replacement::event::Sink;
use crate::facade::state::{Continuous, Duration, LayerChange, TurnStep, Zone};
use crate::facade::zone::Place;
use crate::facade::{CardTable, GameTable, Profile, State, continuous::layers};

use super::LAND;
use super::ability_removal::HUMBLE;
use super::cast::{Game, cast};
use super::events::find;

const OWN: Objects = graveyard_of(&you());
const ALL: Objects = Objects::All {
    zone: Zone::Graveyard,
    filter: Filter::Any,
};

const OWN_GROUPS: Amount = Amount::DividedBy {
    of: &Amount::Count(&OWN),
    by: 7,
};
const ALL_GROUPS: Amount = Amount::DividedBy {
    of: &Amount::Count(&ALL),
    by: 7,
};

static OWN_READER: CardDef = CardDef {
    name: "Test Own Graveyard Reader",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(2),
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: None,
            modifications: &[Modification::ModifyPtBy(
                &Amount::Times(2, &OWN_GROUPS),
                &Amount::Fixed(0),
            )],
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static ALL_READER: CardDef = CardDef {
    name: "Test All Graveyards Reader",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: None,
            modifications: &[Modification::ModifyPtBy(&ALL_GROUPS, &Amount::Fixed(0))],
        })],
        ..OWN_READER.faces[0]
    }],
    tokens: &[],
};

static GIFT: CardDef = CardDef {
    name: "Test Divided Gift",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: vellum_card::mana("{0}"),
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&Effect::GainLife {
            player: Players::You,
            amount: OWN_GROUPS,
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &OWN_READER, &ALL_READER, &HUMBLE, &GIFT]);
const DECK: &[(u8, &str)] = &[
    (30, LAND.name),
    (1, OWN_READER.name),
    (1, ALL_READER.name),
    (1, HUMBLE.name),
    (1, GIFT.name),
];

#[test]
fn divided_amount_updates_with_graveyard_size_control_and_ability_loss() {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    let reader = find(&s, &t, Seat::P0, OWN_READER.name);
    s.board().place(reader, Zone::Battlefield).unwrap();
    let refresh = |s: &mut State| layers::refresh(s, &t, &mut Sink::off()).unwrap();
    let pt = |s: &State| {
        let d = s.derived(reader);
        (d.power, d.toughness)
    };
    refresh(&mut s);
    assert_eq!(pt(&s), (1, 2));
    for (n, power) in [(6, 1), (7, 3), (13, 3), (14, 5)] {
        while s.graveyard(Seat::P0).len() < n {
            let slot = find(&s, &t, Seat::P0, LAND.name);
            s.move_object(&mut Sink::off(), slot, Zone::Graveyard, Place::Top)
                .unwrap();
            assert!(s.is_derived_stale());
        }
        refresh(&mut s);
        assert_eq!(pt(&s), (power, 2), "at {n} cards");
    }

    let slot = *s.graveyard(Seat::P0).last().unwrap();
    s.move_object(&mut Sink::off(), slot, Zone::Exile, Place::Top)
        .unwrap();
    assert!(s.is_derived_stale());
    refresh(&mut s);
    assert_eq!(pt(&s), (3, 2));
    let permanent = s.permanent_at(reader).unwrap();
    s.start_effect(
        s.card_really_is(reader),
        Continuous::Layer(permanent, LayerChange::Control(Seat::P1)),
        Duration::Indefinite,
    )
    .unwrap();
    refresh(&mut s);
    assert_eq!(pt(&s), (1, 2));

    for _ in 0..7 {
        let land = find(&s, &t, Seat::P1, LAND.name);
        s.move_object(&mut Sink::off(), land, Zone::Graveyard, Place::Top)
            .unwrap();
    }
    refresh(&mut s);
    assert_eq!(pt(&s), (3, 2));
    let humility = find(&s, &t, Seat::P0, HUMBLE.name);
    s.board().place(humility, Zone::Battlefield).unwrap();
    refresh(&mut s);
    assert_eq!(pt(&s), (1, 1));
}

#[test]
fn divided_amount_counts_the_shared_graveyard_once() {
    let t = GameTable::new(Format::SHARED_DECK, &CARDS, [DECK, &[]]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    let reader = find(&s, &t, Seat::P0, ALL_READER.name);
    s.board().place(reader, Zone::Battlefield).unwrap();
    for _ in 0..7 {
        let land = find(&s, &t, Seat::P0, LAND.name);
        s.move_object(&mut Sink::off(), land, Zone::Graveyard, Place::Top)
            .unwrap();
    }
    layers::refresh(&mut s, &t, &mut Sink::off()).unwrap();
    assert_eq!(s.derived(reader).power, 2);
}

#[test]
fn divided_amount_rounds_down_when_a_spell_resolves() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for _ in 0..13 {
        g.give(g.me, LAND.name, Zone::Graveyard);
    }
    let gift = g.give(g.me, GIFT.name, Zone::Hand);
    let before = g.s.player(g.me).life().to_i64();
    g.pick(cast(gift));
    g.pass_both();
    assert_eq!(g.s.player(g.me).life().to_i64(), before + 1);
}

#[test]
fn divided_amount_rejects_a_zero_divisor_in_a_nested_amount() {
    static INVALID: CardDef = CardDef {
        faces: &[Face {
            abilities: &[Ability::spell().effect(&Effect::GainLife {
                player: Players::You,
                amount: Amount::Times(
                    2,
                    &Amount::DividedBy {
                        of: &Amount::Fixed(7),
                        by: 0,
                    },
                ),
            })],
            ..GIFT.faces[0]
        }],
        ..GIFT
    };
    assert_eq!(INVALID.check(), Err(vellum_card::Malformed::ZeroDivisor));
}
