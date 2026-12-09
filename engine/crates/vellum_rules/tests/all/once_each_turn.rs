//! Once-each-turn restrictions as offered activations and resolved main-phase triggers.

use vellum_card::prelude::*;

use super::LAND;
use super::cast::{Game, ISLAND, index_of};
use crate::facade::card::ObjectAbility;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Sink;
use crate::facade::zone::Place;
use crate::facade::{CardTable, DecisionKind, Opt, Profile, turn};

static OUTLET: CardDef = card(
    "Test Once Each Turn",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[
            Ability::activated(Cost::NONE)
                .effect(&gain_life(you(), 1))
                .once_each_turn(),
            Ability::activated(Cost::NONE)
                .effect(&gain_life(you(), 2))
                .once_each_turn(),
        ])],
);

static MANA: CardDef = card(
    "Test Once Each Turn Mana",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(&Trigger::main_phase(Players::You))
            .only_if(&Condition::AbilityNotUsedThisTurn)
            .effect(&sequence(&[
                may(
                    you(),
                    &add_mana_of_kind(
                        you(),
                        ManaColor::Green,
                        Amount::Count(&permanents_controlled_by(
                            &Players::EachOpponent,
                            Filter::Subtype(Subtype::Island),
                        )),
                    ),
                ),
                Effect::MarkAbilityUsed,
            ]))])],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &ISLAND, &OUTLET, &MANA]);
const DECK: &[(u8, &str)] = &[
    (20, LAND.name),
    (4, ISLAND.name),
    (2, OUTLET.name),
    (1, MANA.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn activate(slot: Slot, ability: u8) -> Opt {
    Opt::Activate {
        slot,
        ability: ObjectAbility::own(ability),
    }
}

fn offers(game: &mut Game, opt: Opt) -> bool {
    index_of(&game.current(), opt).is_some()
}

#[test]
fn each_ability_and_each_permanent_has_its_own_use() {
    let mut game = game();
    let first = game.give(game.me, OUTLET.name, Zone::Battlefield);
    game.pick(activate(first, 0));
    assert!(!offers(&mut game, activate(first, 0)));
    assert!(offers(&mut game, activate(first, 1)));
    game.pass_both();
    game.pick(activate(first, 1));
    game.pass_both();
    assert!(!offers(&mut game, activate(first, 1)));

    let second = game.give(game.me, OUTLET.name, Zone::Battlefield);
    assert!(offers(&mut game, activate(second, 0)));
    game.pick(activate(second, 0));
    game.pass_both();
    assert!(!offers(&mut game, activate(second, 0)));
    assert!(offers(&mut game, activate(second, 1)));

    game.s.begin_turn().unwrap();
    game.main(game.me);
    assert!(offers(&mut game, activate(first, 0)) || offers(&mut game, activate(second, 0)));
}

#[test]
fn a_permanent_that_leaves_and_returns_gets_a_new_use() {
    for away in [Zone::Hand, Zone::Exile] {
        let mut game = game();
        let slot = game.give(game.me, OUTLET.name, Zone::Battlefield);
        let choice = activate(slot, 0);
        game.pick(choice);
        game.pass_both();
        assert!(!offers(&mut game, choice));
        let old = game.s.object_ref(slot);
        for zone in [away, Zone::Battlefield] {
            game.s
                .move_object(&mut Sink::off(), slot, zone, Place::Top)
                .unwrap();
        }
        assert!(!game.s.is_current(old));
        assert!(offers(&mut game, choice));
    }
}

fn start_main(game: &mut Game, step: TurnStep) {
    turn::begin_step(&mut game.s, &game.t, &mut game.x.events, step).unwrap();
}

#[test]
fn declining_or_adding_zero_mana_leaves_the_later_trigger_available() {
    for decline in [true, false] {
        let mut game = game();
        game.give(game.me, MANA.name, Zone::Battlefield);
        if decline {
            game.give(game.them, ISLAND.name, Zone::Battlefield);
        }
        start_main(&mut game, TurnStep::PrecombatMain);
        assert_eq!(game.decide().kind, DecisionKind::YesNo);
        game.pick(if decline { Opt::No } else { Opt::Yes });
        assert_eq!(game.s.player(game.me).mana()[ManaColor::Green], 0);
        if !decline {
            game.give(game.them, ISLAND.name, Zone::Battlefield);
        }
        start_main(&mut game, TurnStep::PostcombatMain);
        game.pick(Opt::Yes);
        assert_eq!(game.s.player(game.me).mana()[ManaColor::Green], 1);

        start_main(&mut game, TurnStep::PostcombatMain);
        assert!(game.s.triggers().is_empty());
    }
}
