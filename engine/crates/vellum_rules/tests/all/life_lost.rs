//! The life each player lost this turn ([CR 119.3]): "If an effect causes a player to gain life
//! or lose life, that player's life total is adjusted accordingly." Life lost to damage
//! ([CR 120.3a]), to an effect and by paying it ([CR 119.4]) all count, and the count begins
//! again with each turn. It is kept only in a game with a card that reads it.
//!
//! [CR 119.3]: https://yawgatog.com/resources/magic-rules/#R1193
//! [CR 120.3a]: https://yawgatog.com/resources/magic-rules/#R1203a
//! [CR 119.4]: https://yawgatog.com/resources/magic-rules/#R1194

use vellum_card::effect::build::{
    deal_damage_to_any_target, draw, each_opponent, gain_life, if_then, lose_life, sequence, you,
};
use vellum_card::{Amount, Condition, Cost, CostPart, Effect, Players, TargetSpec};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::card::{Ability, CardDef, Face, ObjectAbility, Types};
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::{Count, TurnStep, Zone};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

/// "Test Bolt deals 3 damage to any target", for no mana.
static BOLT: CardDef = CardDef {
    name: "Test Bolt",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::any_target()])
            .effect(&deal_damage_to_any_target(3))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// "Each opponent loses 2 life", for no mana.
static DRAIN: CardDef = CardDef {
    name: "Test Drain",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&lose_life(each_opponent(), 2))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// "Pay 2 life: Draw a card."
static BLOODLETTER: CardDef = CardDef {
    name: "Test Bloodletter",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::activated(Cost::part(&CostPart::Life(2))).effect(&draw(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// "You gain 1 life for each opponent who lost life this turn. If you lost life this turn, you
/// gain 10 life", for no mana: the count read both ways.
static RECKONER: CardDef = CardDef {
    name: "Test Reckoner",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&sequence(&[
            Effect::GainLife {
                player: you(),
                amount: Amount::PlayersWho(
                    Players::EachOpponent,
                    &Condition::LostLifeThisTurn(Players::You),
                ),
            },
            if_then(Condition::LostLifeThisTurn(you()), &gain_life(you(), 10)),
        ]))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &BOLT, &DRAIN, &BLOODLETTER, &RECKONER]);
const READING: &Decklist = &[
    (20, "Test Land"),
    (5, "Test Bolt"),
    (5, "Test Drain"),
    (5, "Test Bloodletter"),
    (5, "Test Reckoner"),
];
/// The same cards but the one that reads the count.
const NOT_READING: &Decklist = &[
    (25, "Test Land"),
    (5, "Test Bolt"),
    (5, "Test Drain"),
    (5, "Test Bloodletter"),
];

/// Casts the card named `name` from `player`'s library, aimed at `target` if it has one, and
/// lets it resolve.
fn cast_from_library(g: &mut Game, player: Seat, name: &str, target: Option<Opt>) -> Slot {
    let slot = g.give(player, name, Zone::Hand);
    g.pick(cast(slot));
    if let Some(target) = target {
        g.pick(target);
    }
    g.pass_both();
    assert_eq!(g.s.object(slot).zone(), Zone::Graveyard);
    slot
}

fn lost(g: &Game, player: Seat) -> u8 {
    g.s.counted(Count::LifeLost, player)
}

/// Passes priority until it is `active`'s precombat main phase of the next turn.
fn next_main(g: &mut Game, active: Seat) {
    let turn = g.s.turn().number();
    while g.s.turn().number() == turn || g.s.turn().step() != TurnStep::PrecombatMain {
        let d = g.decide();
        if d.kind == DecisionKind::Attacker {
            g.pick(Opt::Done);
        } else {
            assert_eq!(d.kind, DecisionKind::Priority);
            g.choose(Choice(0));
        }
    }
    assert_eq!(g.s.turn().active(), active);
}

#[test]
fn life_lost_to_damage_to_an_effect_and_to_a_payment_all_count_for_the_turn() {
    let mut g = Game::with(&CARDS, READING, Profile::EXACT);
    let (me, them) = (g.me, g.them);
    assert!(g.t.can(Capability::LifeLost));
    // Nobody has lost life yet: the Reckoner gains nothing.
    cast_from_library(&mut g, me, "Test Reckoner", None);
    assert_eq!(g.s.player(me).life(), 20);

    // Damage to a player is lost life (CR 120.3a), and so is an effect's loss.
    cast_from_library(&mut g, me, "Test Bolt", Some(Opt::Player(them)));
    assert_eq!((lost(&g, them), lost(&g, me)), (3, 0));
    cast_from_library(&mut g, me, "Test Drain", None);
    assert_eq!((lost(&g, them), g.s.player(them).life()), (5, 15));

    // An opponent lost life: the Reckoner gains 1, and its controller has lost none.
    cast_from_library(&mut g, me, "Test Reckoner", None);
    assert_eq!(g.s.player(me).life(), 21);

    // Paying life is losing it (CR 119.4).
    let bloodletter = g.give(me, "Test Bloodletter", Zone::Battlefield);
    g.pick(Opt::Activate {
        slot: bloodletter,
        ability: ObjectAbility::own(0),
    });
    g.pass_both();
    assert_eq!((lost(&g, me), g.s.player(me).life()), (2, 19));
    cast_from_library(&mut g, me, "Test Reckoner", None);
    assert_eq!(g.s.player(me).life(), 19 + 1 + 10);
    assert_eq!(g.s.check_invariants(&g.t), Ok(()));

    // The next turn begins with nobody having lost life.
    next_main(&mut g, them);
    assert_eq!((lost(&g, me), lost(&g, them)), (0, 0));
    cast_from_library(&mut g, them, "Test Reckoner", None);
    assert_eq!(g.s.player(them).life(), 15);
}

#[test]
fn life_lost_is_not_kept_in_a_game_with_no_card_that_reads_it() {
    let mut g = Game::with(&CARDS, NOT_READING, Profile::EXACT);
    let (me, them) = (g.me, g.them);
    assert!(!g.t.can(Capability::LifeLost));
    cast_from_library(&mut g, me, "Test Bolt", Some(Opt::Player(them)));
    cast_from_library(&mut g, me, "Test Drain", None);
    assert_eq!(g.s.player(them).life(), 15);
    assert_eq!(lost(&g, them), 0);
    assert_eq!(g.s.check_invariants(&g.t), Ok(()));
}
