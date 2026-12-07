use beryl_card::definition::Shape;
use beryl_card::effect::build::{exists, permanents_controlled_by, you};
use beryl_card::{
    Amount, CardDef, CastingOption, Castings, Comparison, Condition, CostPart, Face, FaceIx,
    Filter, ManaCost, Subtype, SubtypeWords, Subtypes, Types,
};

use super::cast::{Game, index_of};
use crate::facade::state::Zone;
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, Decklist, Opt, Profile, TurnStep};

const FIRST_SPELL: Condition = Condition::Compare(
    Amount::SpellsCastThisGame(you()),
    Comparison::Equal,
    Amount::Fixed(0),
);
const OPPONENTS_TURN: Condition = Condition::Not(&Condition::TurnOf(you()));
const CONTROLS_SWAMP: Condition = exists(&permanents_controlled_by(
    &you(),
    Filter::Subtype(Subtype::Swamp),
));

static FIRST: CardDef = CardDef {
    name: "Test First Spell",
    shape: Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::INSTANT,
        cost: ManaCost::generic(6),
        casting: &[CastingOption::alternative_if(
            &FIRST_SPELL,
            ManaCost::NONE,
            &[],
        )],
        ..Face::EMPTY
    }],
};

static OFF_TURN: CardDef = CardDef {
    name: "Test Off Turn",
    faces: &[Face {
        casting: &[CastingOption::alternative_if(
            &OPPONENTS_TURN,
            ManaCost::NONE,
            &[],
        )],
        ..FIRST.faces[0]
    }],
    ..FIRST
};

static LIFE: CardDef = CardDef {
    name: "Test Life Cast",
    faces: &[Face {
        casting: &[CastingOption::alternative_if(
            &CONTROLS_SWAMP,
            ManaCost::NONE,
            &[CostPart::Life(4)],
        )],
        ..FIRST.faces[0]
    }],
    ..FIRST
};

static SWAMP: CardDef = CardDef {
    name: "Test Swamp",
    shape: Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::LAND,
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Swamp])),
        ..Face::EMPTY
    }],
};

static CARDS: CardTable = CardTable::new(&[&super::LAND, &FIRST, &OFF_TURN, &LIFE, &SWAMP]);
const DECK: &Decklist = &[
    (24, super::LAND.name),
    (4, FIRST.name),
    (4, OFF_TURN.name),
    (4, LIFE.name),
    (4, SWAMP.name),
];

#[test]
fn the_first_spell_can_be_free_on_the_opponents_first_upkeep() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let slot = g.give(g.them, FIRST.name, Zone::Hand);
    let second = g.give(g.them, FIRST.name, Zone::Hand);
    assert!(g.t.can(Capability::SpellsCastThisGame));
    g.at(g.me, TurnStep::Upkeep);
    g.choose(Choice(0));
    let free = Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };
    assert!(index_of(&g.current(), free).is_some());
    g.pick(free);
    assert_eq!(g.s.spells_cast_this_game(g.them), 1);
    assert_eq!(g.s.spells_cast_this_game(g.me), 0);
    g.pass_both();
    let turn = g.s.turn().number();
    while g.s.turn().number() == turn {
        g.choose(Choice(0));
    }
    assert_eq!(g.s.spells_cast_this_game(g.them), 1);
    assert!(!g.offers_cast(second));
}

#[test]
fn the_off_turn_cost_is_available_only_on_the_other_players_turn() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let slot = g.give(g.me, OFF_TURN.name, Zone::Hand);
    assert!(!g.offers_cast(slot));
    g.at(g.them, TurnStep::Upkeep);
    g.choose(Choice(0));
    assert!(g.offers_cast(slot));
}

#[test]
fn a_swamp_makes_the_life_cost_available() {
    for controls_swamp in [false, true] {
        let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
        let slot = g.give(g.me, LIFE.name, Zone::Hand);
        if controls_swamp {
            g.give(g.me, SWAMP.name, Zone::Battlefield);
        }
        assert_eq!(g.offers_cast(slot), controls_swamp);
        if controls_swamp {
            g.pick(Opt::Cast {
                slot,
                face: FaceIx::FRONT,
                costs: Castings::only(0),
            });
            assert_eq!(g.s.player(g.me).life(), 16);
        }
    }
}

#[test]
fn the_game_count_widens_without_losing_spells() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for _ in 0..u8::MAX {
        g.s.record_spell_cast_game(&g.t, g.me).unwrap();
    }
    assert!(g.s.record_spell_cast_game(&g.t, g.me).is_err());
    assert_eq!(g.s.spells_cast_this_game(g.me), u8::MAX);
    let mut large = g.s.widen();
    large.record_spell_cast_game(&g.t, g.me).unwrap();
    assert_eq!(large.spells_cast_this_game(g.me), 256);
}
