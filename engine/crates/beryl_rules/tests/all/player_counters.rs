//! Energy is paid from the player during resolution (see CR 107.14 and CR 118.12).
//!
//! Implements: none. Exercises player counter gains and costs through decisions.

use beryl_card::definition::Shape;
use beryl_card::{
    Ability, Amount, CardDef, Condition, Cost, CostPart, CounterKind, Effect, Face, ObjectAbility,
    Players, Trigger, Types,
    effect::build::{add_player_counters, may_pay_counters, reflexive, sequence},
};

use super::{LAND, cast::Game};
use crate::facade::card::Purpose;
use crate::facade::decision::DecisionKind;
use crate::facade::fixed::Full;
use crate::facade::ids::Slot;
use crate::facade::state::{StackItem, Zone};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Decklist, Opt, Profile};

const ENERGY: CounterKind = CounterKind::Energy;
static ENERGY_DEVICE: CardDef = CardDef {
    name: "Test Energy Device",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::activated(Cost::NONE).effect(&add_player_counters(Players::You, ENERGY, 1)),
            Ability::activated(Cost::NONE).effect(&add_player_counters(Players::You, ENERGY, 2)),
            Ability::activated(Cost::NONE).effect(&add_player_counters(Players::You, ENERGY, 3)),
            Ability::activated(Cost::NONE).effect(&sequence(&[
                may_pay_counters(Players::You, ENERGY, 3),
                reflexive(Condition::Did, 4),
            ])),
            Ability::triggered(&Trigger::REFLEXIVE).effect(&Effect::GainLife {
                player: Players::You,
                amount: Amount::Fixed(1),
            }),
            Ability::activated(Cost::of_parts(&[
                CostPart::PayCounters(ENERGY, 1),
                CostPart::PayCounters(ENERGY, 2),
            ]))
            .effect(&Effect::GainLife {
                player: Players::You,
                amount: Amount::PlayerCounters(Players::You, ENERGY),
            }),
            Ability::triggered(&Trigger::step(beryl_card::TurnStep::Upkeep, Players::You)).effect(
                &sequence(&[
                    Effect::GainLife {
                        player: Players::You,
                        amount: Amount::Fixed(1),
                    },
                    add_player_counters(Players::You, ENERGY, 1),
                ]),
            ),
        ],
        ..Face::EMPTY
    }],
    tokens: &[],
};
static CARDS: CardTable = CardTable::new(&[&LAND, &ENERGY_DEVICE]);
const DECK: &Decklist = &[(40, "Test Land"), (4, "Test Energy Device")];

fn game() -> (Game, Slot) {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let device = game.give(game.me, ENERGY_DEVICE.name, Zone::Battlefield);
    assert!(game.t.can(Capability::PlayerCounters));
    (game, device)
}

fn activate(game: &mut Game, slot: Slot, index: u8) {
    game.pick(Opt::Activate {
        slot,
        ability: ObjectAbility::own(index),
    });
    game.pass_both();
}

#[test]
fn gains_of_one_two_and_three_are_spent_to_fire_a_reflexive_trigger() {
    for (i, count) in (0..3).zip(1..=3) {
        let (mut game, device) = game();
        activate(&mut game, device, i);
        assert_eq!(game.s.player_counters_of(game.me, ENERGY), count);
        activate(&mut game, device, 3);
        if count < 3 {
            assert_eq!(game.current().kind, DecisionKind::Priority);
            assert!(game.s.stack().is_empty());
            assert_eq!(game.s.player_counters_of(game.me, ENERGY), count);
        } else {
            let prompt = game.current().prompt;
            assert_eq!(prompt.purpose, Purpose::PayCounters);
            assert_eq!(prompt.counter_cost(), Some((ENERGY, 3)));
            game.pick(Opt::Yes);
            assert_eq!(game.s.player_counters_of(game.me, ENERGY), 0);
            assert!(matches!(
                game.s.stack().last().unwrap().item,
                StackItem::Triggered { .. }
            ));
            assert_eq!(game.s.player(game.me).life(), 20);
            game.pass_both();
            assert_eq!(game.s.player(game.me).life(), 21);
        }
    }
}

#[test]
fn declining_leaves_energy_and_triggers_nothing() {
    let (mut game, device) = game();
    activate(&mut game, device, 2);
    activate(&mut game, device, 3);
    game.pick(Opt::No);
    assert_eq!(game.s.player_counters_of(game.me, ENERGY), 3);
    assert!(game.s.stack().is_empty());
}

#[test]
fn activations_check_the_total_counter_cost_and_can_count_the_remaining_energy() {
    let (mut game, device) = game();
    activate(&mut game, device, 1);
    let wanted = Opt::Activate {
        slot: device,
        ability: ObjectAbility::own(5),
    };
    assert!(super::cast::index_of(&game.current(), wanted).is_none());
    activate(&mut game, device, 2);
    activate(&mut game, device, 5);
    assert_eq!(game.s.player_counters_of(game.me, ENERGY), 2);
    assert_eq!(game.s.player(game.me).life(), 22);
}

#[test]
fn ninth_player_counter_row_is_full_in_small_and_fits_in_large() {
    let (mut game, _) = game();
    for &kind in &CounterKind::ALL[..8] {
        game.s.add_player_counters(game.me, kind, 1).unwrap();
    }
    let ninth = CounterKind::ALL[8];
    assert_eq!(
        game.s.add_player_counters(game.me, ninth, 1),
        Err(Full::here())
    );
    assert_eq!(game.s.player_counters_of(game.me, ninth), 0);
    let mut large = game.s.widen();
    large.add_player_counters(game.me, ninth, 1).unwrap();
    assert_eq!(large.player_counters(game.me).count(), 9);
    assert_eq!(large.player_counters_of(game.me, ninth), 1);
    assert!(large.fits::<crate::facade::layout::Small>(&game.t).is_err());

    // Removing the ninth row down to zero lets the state narrow back to Small, while a count
    // above Small's byte limit still requires Large until spent back into range.
    large.remove_player_counters(game.me, ninth, 1);
    assert_eq!(large.player_counters_of(game.me, ninth), 0);
    assert_eq!(large.player_counters(game.me).count(), 8);
    assert!(large.fits::<crate::facade::layout::Small>(&game.t).is_ok());
    let narrowed = large
        .try_relayout::<crate::facade::layout::Small>(&game.t)
        .unwrap();
    assert_eq!(narrowed.player_counters(game.me).count(), 8);
    assert_eq!(narrowed.player_counters_of(game.me, CounterKind::ALL[0]), 1);

    let first = CounterKind::ALL[0];
    large
        .add_player_counters(game.me, first, u32::from(u8::MAX))
        .unwrap();
    assert_eq!(large.player_counters_of(game.me, first), 256);
    assert!(large.fits::<crate::facade::layout::Small>(&game.t).is_err());
    large.remove_player_counters(game.me, first, 1);
    assert!(large.fits::<crate::facade::layout::Small>(&game.t).is_ok());
}

#[test]
fn energy_renders_as_symbols() {
    let rendered = beryl_card::render::render(&ENERGY_DEVICE);
    assert!(rendered.contains("You get {E}{E}."), "{rendered}");
    assert!(rendered.contains("gain 1 life and get {E}."), "{rendered}");
    assert!(
        rendered.contains("You may pay {E}{E}{E}. When you do, you gain 1 life."),
        "{rendered}"
    );
}
