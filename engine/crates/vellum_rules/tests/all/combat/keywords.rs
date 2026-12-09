//! Combat keyword tests of the damage assignment and destruction paths.

use vellum_card::{Amount, Effect, Recipients};
use vellum_kernel::format::Format;

use super::{BEAR, GIANT, GOLEM, Game, options, stop_at};
use crate::cast::{Game as CastGame, cast};
use crate::facade::actions::destroy::destroy;
use crate::facade::card::{
    Ability, CardDef, Cost, CostPart, Face, Keywords, ManaCost, ObjectAbility, Objects, Types,
};
use crate::facade::filter::Filter;
use crate::facade::profile::Breakpoint;
use crate::facade::replacement::event::Sink;
use crate::facade::state::{Continuous, Duration, LayerChange, Zone};
use crate::facade::zone::Place;
use crate::facade::{CardTable, DecisionKind, Decklist, GameTable, Opt, Profile, TurnStep};

#[test]
fn trample_reaches_the_player_only_once_every_blocker_is_dealt_lethal_damage() {
    // A 5/5 trampler blocked by two 2/2s must kill one, a pick made for its controller as the
    // only one. Killing both leaves 1 for the player; stopping after one puts the rest on
    // that one.
    for both in [false, true] {
        let mut g = Game::new();
        let (a, d) = (g.attacker, g.defender());
        let wurm = g.put(a, "Wurm");
        let x = g.put(d, "Bear");
        let y = g.put(d, "Bear");
        g.pass_to_combat();
        g.pick(DecisionKind::Attacker, Opt::attack(wurm));
        g.pick(DecisionKind::Blocker, Opt::Block(x.min(y)));
        g.pick(DecisionKind::Blocker, Opt::Block(x.max(y)));
        let division = g.expect(DecisionKind::DamageDivision);
        let [Opt::Done, Opt::Lethal(other)] = options(&division)[..] else {
            panic!("{division:?}");
        };
        // With both picked, "done" is the only option left, and it is taken for them.
        let pick = if both { Opt::Lethal(other) } else { Opt::Done };
        g.pick(DecisionKind::DamageDivision, pick);
        g.finish_combat();
        assert_eq!(g.on_battlefield(other), !both);
        assert!(!g.on_battlefield(if other == x { y } else { x }));
        assert_eq!(g.life(d), if both { 19 } else { 20 });
    }
}

#[test]
fn a_trampler_whose_blockers_all_left_assigns_its_damage_to_the_player() {
    // CR 702.19d: with no creature blocking it when damage is assigned, a blocked trampler's
    // damage goes to the player, where another blocked attacker's goes nowhere.
    let mut g = Game::new();
    let (a, d) = (g.attacker, g.defender());
    let wurm = g.put(a, "Wurm");
    let bear = g.put(d, "Bear");
    g.pass_to_combat();
    g.pick(DecisionKind::Attacker, Opt::attack(wurm));
    g.pick(DecisionKind::Blocker, Opt::Block(bear));
    stop_at(&mut g, TurnStep::DeclareBlockers);
    g.s.move_object(&mut Sink::off(), bear, Zone::Graveyard, Place::Top)
        .unwrap();
    g.finish_combat();
    assert_eq!(g.life(d), 15);
}

#[test]
fn indestructible_survives_lethal_damage_and_destruction() {
    // The Golem blocks a 4/4 and keeps 4 damage on it; an effect that destroys it does
    // nothing.
    let mut g = Game::new();
    let (a, d) = (g.attacker, g.defender());
    let giant = g.put(a, "Giant");
    let golem = g.put(d, "Golem");
    g.pass_to_combat();
    g.pick(DecisionKind::Attacker, Opt::attack(giant));
    g.pick(DecisionKind::Blocker, Opt::Block(golem));
    g.finish_combat();
    assert!(g.on_battlefield(golem));
    assert_eq!(g.s.object(golem).damage(), 4);
    let golem_ref = g.s.permanent(g.s.object_ref(golem)).unwrap();
    destroy(
        &mut crate::facade::game::Game::new(&mut g.s, &g.t, &mut Sink::off()),
        golem_ref,
    )
    .unwrap();
    assert!(g.on_battlefield(golem));
}

creature!(
    VIPER,
    "Viper",
    5 / 5,
    Keywords::DEATHTOUCH.union(Keywords::TRAMPLE)
);
creature!(SNAKE, "Snake", 0 / 2, Keywords::DEATHTOUCH);

const STING_EFFECT: Effect = Effect::DealDamage {
    to: Recipients::Permanents(Objects::All {
        zone: Zone::Battlefield,
        filter: Filter::Types(Types::CREATURE),
    }),
    amount: Amount::Fixed(1),
};

static STING: CardDef = CardDef {
    name: "Sting",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::generic(0),
        types: Types::INSTANT,
        keywords: Keywords::DEATHTOUCH,
        abilities: &[Ability::spell().effect(&STING_EFFECT)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static DARTER: CardDef = CardDef {
    name: "Test Darter",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[
            Ability::activated(Cost::of(ManaCost::generic(0), &[CostPart::SACRIFICE]))
                .effect(&STING_EFFECT),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static DEATHTOUCH_CARDS: CardTable =
    CardTable::new(&[&BEAR, &GIANT, &GOLEM, &SNAKE, &VIPER, &STING, &DARTER]);

fn deathtouch_game() -> Game {
    const DECK: &Decklist = &[
        (4, "Bear"),
        (4, "Giant"),
        (4, "Golem"),
        (4, "Snake"),
        (4, "Viper"),
    ];
    let t = GameTable::new(Format::CONSTRUCTED, &DEATHTOUCH_CARDS, [DECK, DECK]).unwrap();
    Game::with_table(t, 1)
}

#[test]
fn deathtouch_trample_assigns_one_to_each_blocker() {
    for second_blocker in [false, true] {
        let mut g = deathtouch_game();
        let (a, d) = (g.attacker, g.defender());
        let viper = g.put(a, "Viper");
        let giant = g.put(d, "Giant");
        let golem = second_blocker.then(|| g.put(d, "Golem"));
        g.pass_to_combat();
        g.pick(DecisionKind::Attacker, Opt::attack(viper));
        g.pick(DecisionKind::Blocker, Opt::Block(giant));
        if let Some(golem) = golem {
            g.pick(DecisionKind::Blocker, Opt::Block(golem));
            g.pick(DecisionKind::DamageDivision, Opt::Lethal(giant));
            g.pick(DecisionKind::DamageDivision, Opt::Lethal(golem));
        }
        g.finish_combat();
        assert!(!g.on_battlefield(giant));
        if let Some(golem) = golem {
            assert!(g.on_battlefield(golem));
            assert_eq!(g.s.object(golem).damage(), 1);
            assert!(!g.s.object(golem).took_deathtouch_damage());
        }
        assert_eq!(g.life(d), if second_blocker { 17 } else { 16 });
    }
}

#[test]
fn a_creature_with_zero_power_deals_no_deathtouch_damage() {
    let mut g = deathtouch_game();
    let (a, d) = (g.attacker, g.defender());
    let snake = g.put(a, "Snake");
    let giant = g.put(d, "Giant");
    g.pass_to_combat();
    g.pick(DecisionKind::Attacker, Opt::attack(snake));
    g.pick(DecisionKind::Blocker, Opt::Block(giant));
    g.finish_combat();
    assert!(g.on_battlefield(giant));
    assert_eq!(g.s.object(giant).damage(), 0);
    assert!(!g.on_battlefield(snake));
}

fn damage_spell_game(deck: &Decklist) -> CastGame {
    let profile = Profile {
        breakpoint: Some(Breakpoint {
            turn: 1,
            step: TurnStep::PrecombatMain,
        }),
        ..Profile::EXACT
    };
    CastGame::with(&DEATHTOUCH_CARDS, deck, profile)
}

#[test]
fn a_spell_with_deathtouch_destroys_creatures_with_noncombat_damage() {
    let mut g = damage_spell_game(&[(17, "Bear"), (1, "Giant"), (1, "Golem"), (1, "Sting")]);
    let giant = g.give(g.them, "Giant", Zone::Battlefield);
    let golem = g.give(g.them, "Golem", Zone::Battlefield);
    let sting = g.give(g.me, "Sting", Zone::Hand);
    g.pick(cast(sting));
    g.pass_both();
    g.decide();
    assert_eq!(g.s.object(sting).zone(), Zone::Graveyard);
    assert!(!g.s.object(giant).on_battlefield());
    assert!(g.s.object(golem).on_battlefield());
    assert_eq!(g.s.object(golem).damage(), 1);
    assert!(!g.s.object(golem).took_deathtouch_damage());
}

#[test]
fn a_sacrificed_source_uses_its_last_known_deathtouch() {
    let mut g = damage_spell_game(&[(17, "Bear"), (1, "Giant"), (1, "Viper"), (1, "Test Darter")]);
    let darter = g.give(g.me, "Test Darter", Zone::Battlefield);
    let giant = g.give(g.them, "Giant", Zone::Battlefield);
    let permanent = g.s.permanent_at(darter).unwrap();
    g.s.start_effects(
        g.t.index_of(&VIPER).unwrap(),
        &[Continuous::Layer(
            permanent,
            LayerChange::AddKeywords(Keywords::DEATHTOUCH),
        )],
        Duration::EndOfTurn,
    )
    .unwrap();
    g.pick(Opt::Activate {
        slot: darter,
        ability: ObjectAbility::own(0),
    });
    assert_eq!(g.s.object(darter).zone(), Zone::Graveyard);
    assert!(!g.s.keywords(&g.t, darter).contains(Keywords::DEATHTOUCH));
    g.pass_both();
    g.decide();
    assert_eq!(g.s.object(giant).zone(), Zone::Graveyard);
}
