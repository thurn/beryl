use vellum_card::effect::build::{change_rule, counter, draw, gain_life, sequence, target, you};
use vellum_card::{
    Ability, CardDef, Colors, Duration, Face, Filter, Governed, Keywords, ManaCost, Objects,
    Players, RuleChange, TargetSpec, TurnStep, Types, When, Zone,
};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::ids::Slot;
use crate::facade::{CardTable, DecisionKind, Decklist, Profile, turn};

const fn protection(filter: Filter) -> RuleChange {
    RuleChange {
        players: Players::You,
        what: Governed::Counter(Objects::All {
            zone: Zone::Stack,
            filter,
        }),
        when: When::Never,
    }
}

const fn card(name: &'static str, face: &'static Face) -> CardDef {
    CardDef {
        name,
        shape: vellum_card::definition::Shape::Single,
        faces: std::slice::from_ref(face),
        tokens: &[],
    }
}

static GUARD: CardDef = card(
    "Test Counter Guard",
    &Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::rule_change(&protection(Filter::Colors(
            Colors::GREEN,
        )))],
        has_mana_cost: true,
        ..Face::EMPTY
    },
);

static TURN_GUARD: CardDef = card(
    "Test Turn Guard",
    &Face {
        cost: ManaCost::new(1, [0; 6]),
        types: Types::INSTANT,
        abilities: &[
            Ability::spell().effect(&change_rule(&protection(Filter::Any), Duration::EndOfTurn))
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    },
);

const GREEN_FACE: Face = Face {
    cost: ManaCost::new(1, [0; 6]),
    types: Types::INSTANT,
    colors: Colors::GREEN,
    abilities: &[Ability::spell().effect(&gain_life(you(), 1))],
    has_mana_cost: true,
    ..Face::EMPTY
};

static GREEN_SPELL: CardDef = card("Test Green Spell", &GREEN_FACE);

static BLUE_SPELL: CardDef = card(
    "Test Blue Spell",
    &Face {
        colors: Colors::BLUE,
        ..GREEN_FACE
    },
);

static DEVOID_SPELL: CardDef = card(
    "Test Devoid Spell",
    &Face {
        keywords: Keywords::DEVOID,
        ..GREEN_FACE
    },
);

static COUNTER: CardDef = card(
    "Test Counter and Draw",
    &Face {
        cost: ManaCost::new(1, [0; 6]),
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&sequence(&[counter(target()), draw(you(), 1)]))],
        has_mana_cost: true,
        ..Face::EMPTY
    },
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &GUARD,
    &TURN_GUARD,
    &GREEN_SPELL,
    &BLUE_SPELL,
    &DEVOID_SPELL,
    &COUNTER,
]);

const DECK: &Decklist = &[
    (20, LAND.name),
    (2, GUARD.name),
    (2, TURN_GUARD.name),
    (2, GREEN_SPELL.name),
    (2, BLUE_SPELL.name),
    (2, DEVOID_SPELL.name),
    (2, COUNTER.name),
];

fn game() -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for player in [g.me, g.them] {
        for _ in 0..3 {
            g.give(player, LAND.name, Zone::Battlefield);
        }
    }
    g
}

fn attempt_counter(g: &mut Game, name: &str) -> Slot {
    let spell = g.give(g.me, name, Zone::Hand);
    let counter = g.give(g.them, COUNTER.name, Zone::Hand);
    g.pick(cast(spell));
    g.pick(cast(counter));
    if g.current().kind == DecisionKind::Target {
        g.pick_object(spell);
    }
    assert_eq!(g.s.stack().len(), 2);
    spell
}

#[test]
fn a_static_rule_protects_only_matching_spells_and_the_counterspell_still_draws() {
    for (name, expected) in [
        (GREEN_SPELL.name, Zone::Stack),
        (BLUE_SPELL.name, Zone::Graveyard),
        (DEVOID_SPELL.name, Zone::Graveyard),
    ] {
        let mut g = game();
        g.give(g.me, GUARD.name, Zone::Battlefield);
        let drawn = g.on_top(g.them, LAND.name);
        let spell = attempt_counter(&mut g, name);
        g.pass_both();
        assert_eq!(g.s.object(spell).zone(), expected);
        assert_eq!(g.s.object(drawn).zone(), Zone::Hand);
    }
}

#[test]
fn a_static_rule_stops_protecting_spells_when_its_source_leaves() {
    let mut g = game();
    let source = g.give(g.me, GUARD.name, Zone::Battlefield);
    let spell = attempt_counter(&mut g, GREEN_SPELL.name);
    g.s.move_object(
        &mut crate::facade::replacement::event::Sink::off(),
        source,
        Zone::Graveyard,
        crate::facade::zone::Place::Top,
    )
    .unwrap();
    g.pass_both();
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
}

#[test]
fn a_resolved_rule_protects_spells_until_cleanup() {
    let mut g = game();
    let guard = g.give(g.me, TURN_GUARD.name, Zone::Hand);
    g.pick(cast(guard));
    g.pass_both();

    let spell = attempt_counter(&mut g, BLUE_SPELL.name);
    g.pass_both();
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    g.pass_both();

    g.at(g.me, TurnStep::End);
    turn::end_step(&mut g.s, &g.t, &mut g.x.events).unwrap();
    turn::begin_turn(&mut g.s, &g.t, &mut g.x.events).unwrap();
    g.at(g.me, TurnStep::Upkeep);

    let spell = attempt_counter(&mut g, GREEN_SPELL.name);
    g.pass_both();
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
}
