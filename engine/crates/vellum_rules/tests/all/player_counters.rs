//! Energy is paid from the player during resolution (see CR 107.14 and CR 118.12), a fixed
//! amount or any amount the player chooses (see CR 107.1c).
//!
//! Implements: none. Exercises player counter gains and costs through decisions.

use vellum_card::definition::Shape;
use vellum_card::{
    Ability, Amount, CardDef, Condition, Cost, CostPart, CounterKind, Effect, Face, Filter,
    ManaCost, ObjectAbility, Players, Trigger, Types,
    effect::build::{
        add_player_counters, destroy, may_pay_any_counters, may_pay_counters, permanents,
        reflexive, sequence,
    },
};

use super::{LAND, cast::Game};
use crate::facade::card::Purpose;
use crate::facade::decision::DecisionKind;
use crate::facade::fixed::Full;
use crate::facade::ids::Slot;
use crate::facade::state::{StackItem, Zone};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, Decklist, Opt, Profile};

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
            Ability::triggered(&Trigger::step(vellum_card::TurnStep::Upkeep, Players::You)).effect(
                &sequence(&[
                    Effect::GainLife {
                        player: Players::You,
                        amount: Amount::Fixed(1),
                    },
                    add_player_counters(Players::You, ENERGY, 1),
                ]),
            ),
        ],
        has_mana_cost: true,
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
        .add_player_counters(game.me, first, u64::from(u8::MAX))
        .unwrap();
    assert_eq!(large.player_counters_of(game.me, first), 256);
    assert!(large.fits::<crate::facade::layout::Small>(&game.t).is_err());
    large.remove_player_counters(game.me, first, 1);
    assert!(large.fits::<crate::facade::layout::Small>(&game.t).is_ok());
}

#[test]
fn energy_renders_as_symbols() {
    let rendered = vellum_card::render::render(&ENERGY_DEVICE);
    assert!(rendered.contains("You get {E}{E}."), "{rendered}");
    assert!(rendered.contains("gain 1 life and get {E}."), "{rendered}");
    assert!(
        rendered.contains("You may pay {E}{E}{E}. When you do, you gain 1 life."),
        "{rendered}"
    );
}

/// "Destroy each artifact, creature, and enchantment with mana value less than or equal to
/// the amount of {E} paid this way."
const SWEEP: Effect = destroy(permanents(Filter::All(&[
    Filter::Types(
        Types::ARTIFACT
            .union(Types::CREATURE)
            .union(Types::ENCHANTMENT),
    ),
    Filter::ManaValueAtMostOf(&Amount::ThatMany),
])));

/// A land, so that its own sweep leaves it: get {E}; get {E}{E}, then pay any amount of {E}
/// and sweep; pay any amount of {E} and sweep, getting none first.
static ENERGY_FIELD: CardDef = CardDef {
    name: "Test Energy Field",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[
            Ability::activated(Cost::NONE).effect(&add_player_counters(Players::You, ENERGY, 1)),
            Ability::activated(Cost::NONE).effect(&sequence(&[
                add_player_counters(Players::You, ENERGY, 2),
                may_pay_any_counters(Players::You, ENERGY),
                SWEEP,
            ])),
            Ability::activated(Cost::NONE).effect(&sequence(&[
                may_pay_any_counters(Players::You, ENERGY),
                SWEEP,
            ])),
            Ability::activated(Cost::NONE).effect(&sequence(&[
                may_pay_any_counters(Players::You, ENERGY),
                may_pay_any_counters(Players::You, ENERGY),
            ])),
        ],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A permanent of `types` with mana cost `generic`, or with none, and a 2/2 if a `creature`.
const fn victim(types: Types, generic: Option<u8>, creature: bool) -> Face {
    Face {
        types,
        cost: match generic {
            Some(n) => ManaCost::generic(n),
            None => ManaCost::NONE,
        },
        has_mana_cost: generic.is_some(),
        power: if creature { Some(2) } else { None },
        toughness: if creature { Some(2) } else { None },
        ..Face::EMPTY
    }
}

static MOX: CardDef = CardDef {
    name: "Test Mox",
    shape: Shape::Single,
    faces: &[victim(Types::ARTIFACT, None, false)],
    tokens: &[],
};
static SHRINE: CardDef = CardDef {
    name: "Test Shrine",
    shape: Shape::Single,
    faces: &[victim(Types::ENCHANTMENT, Some(1), false)],
    tokens: &[],
};
static BEAR: CardDef = CardDef {
    name: "Test Bear",
    shape: Shape::Single,
    faces: &[victim(Types::CREATURE, Some(2), true)],
    tokens: &[],
};
static GOLEM: CardDef = CardDef {
    name: "Test Golem",
    shape: Shape::Single,
    faces: &[victim(
        Types::ARTIFACT.union(Types::CREATURE),
        Some(3),
        true,
    )],
    tokens: &[],
};
static SWEEP_CARDS: CardTable =
    CardTable::new(&[&LAND, &ENERGY_FIELD, &MOX, &SHRINE, &BEAR, &GOLEM]);
const SWEEP_DECK: &Decklist = &[
    (40, "Test Land"),
    (1, "Test Energy Field"),
    (1, "Test Mox"),
    (1, "Test Shrine"),
    (1, "Test Bear"),
    (1, "Test Golem"),
];

/// A game with the field and a land for each player, and each player's permanents of mana
/// value 0 to 3, in that order.
fn sweep_game() -> (Game, Slot, [[Slot; 5]; 2]) {
    let mut game = Game::with(&SWEEP_CARDS, SWEEP_DECK, Profile::EXACT);
    let field = game.give(game.me, ENERGY_FIELD.name, Zone::Battlefield);
    let mut each = [[field; 5]; 2];
    for (i, player) in [game.me, game.them].into_iter().enumerate() {
        for (j, card) in [&LAND, &MOX, &SHRINE, &BEAR, &GOLEM]
            .into_iter()
            .enumerate()
        {
            each[i][j] = game.give(player, card.name, Zone::Battlefield);
        }
    }
    (game, field, each)
}

/// Which of each player's permanents, land first and then by mana value, are still on the
/// battlefield.
fn left(game: &Game, each: &[[Slot; 5]; 2]) -> [[bool; 5]; 2] {
    each.map(|row| row.map(|slot| game.s.object(slot).zone() == Zone::Battlefield))
}

/// What is left after paying `paid` of the energy the field's ability `ability` offers, once
/// the player has `before` energy: the numbers offered, the energy left and the permanents.
fn pay_any(ability: u8, before: u8, paid: Option<u8>) -> (Option<Vec<u8>>, u32, [[bool; 5]; 2]) {
    let (mut game, field, each) = sweep_game();
    for _ in 0..before {
        activate(&mut game, field, 0);
    }
    activate(&mut game, field, ability);
    let offered = paid.map(|paid| {
        let d = game.current();
        assert_eq!(d.kind, DecisionKind::Mode);
        assert_eq!(d.prompt.purpose, Purpose::PayAnyCounters);
        assert_eq!(d.prompt.counter_kind(), Some(ENERGY));
        let numbers: Vec<u8> = (0..d.len())
            .filter_map(|i| match d.candidates.option(Choice(i as u16)) {
                Some(Opt::Number(n)) => Some(n),
                _ => None,
            })
            .collect();
        assert_eq!(u16::from(*numbers.last().unwrap()), d.prompt.count);
        game.pick(Opt::Number(paid));
        numbers
    });
    let energy = u32::from(game.s.player_counters_of(game.me, ENERGY));
    assert!(game.s.stack().is_empty());
    (offered, energy, left(&game, &each))
}

#[test]
fn variable_energy_payment_uses_the_exact_balance_and_answer() {
    use crate::facade::decision::{Candidates, Replay, Step};
    use crate::facade::{Scratch, apply, next};

    for (balance, paid) in [
        (128, 33),
        (129, 33),
        (70_003, 66_001),
        (u64::MAX, u64::MAX - 7),
    ] {
        let (game, field, _) = sweep_game();
        let mut state = game.s.widen();
        let mut scratch = Scratch::new();
        state.add_player_counters(game.me, ENERGY, balance).unwrap();

        let Step::Decide(priority) = next(&mut state, &game.t, &mut scratch, &mut Replay) else {
            panic!("expected priority");
        };
        let activation: Opt = Opt::Activate {
            slot: field,
            ability: ObjectAbility::own(2),
        };
        let activation = vellum_kernel::relayout::Relayout::relayout(&activation);
        let activate = (0..u16::try_from(priority.len()).unwrap())
            .map(Choice)
            .find(|&c| priority.candidates.option(c) == Some(activation))
            .expect("the field's payment ability");
        apply(&mut state, &game.t, &mut scratch, &mut Replay, activate);
        for _ in 0..2 {
            apply(&mut state, &game.t, &mut scratch, &mut Replay, Choice(0));
        }

        let Step::Decide(payment) = next(&mut state, &game.t, &mut scratch, &mut Replay) else {
            panic!("expected a payment");
        };
        assert_eq!(payment.prompt.purpose, Purpose::PayAnyCounters);
        let answer = if balance == 128 {
            assert_eq!(
                payment.candidates.options().collect::<Vec<_>>(),
                (0..=balance).map(Opt::Number).collect::<Vec<_>>(),
            );
            Choice(33)
        } else {
            assert_eq!(payment.candidates, Candidates::NumberRange(balance));
            if let Some(over) = balance.checked_add(1) {
                assert_eq!(payment.candidates.option(Choice::Number(over)), None);
            }
            Choice::Number(paid)
        };
        assert_eq!(payment.candidates.option(answer), Some(Opt::Number(paid)));
        apply(&mut state, &game.t, &mut scratch, &mut Replay, answer);
        assert_eq!(state.player_counters_of(game.me, ENERGY), balance - paid);
    }
}

#[test]
fn a_recorded_range_answer_survives_widening_during_resolution() {
    use crate::facade::{Replay, Scratch, apply};

    let (mut game, field, _) = sweep_game();
    game.s.add_player_counters(game.me, ENERGY, 129).unwrap();
    activate(&mut game, field, 3);
    game.choose(Choice::Number(70));

    let payment = game.current();
    assert_eq!(payment.prompt.purpose, Purpose::PayAnyCounters);
    assert_eq!(payment.prompt.count, 59);
    let mut state = game.s.widen();
    apply(
        &mut state,
        &game.t,
        &mut Scratch::new(),
        &mut Replay,
        Choice(3),
    );
    assert_eq!(state.player_counters_of(game.me, ENERGY), 56);
    assert!(state.stack().is_empty());
}

const ALL_LEFT: [bool; 5] = [true; 5];

#[test]
fn paying_no_energy_still_destroys_each_permanent_of_mana_value_zero() {
    let (offered, energy, left) = pay_any(1, 0, Some(0));
    assert_eq!(offered, Some(vec![0, 1, 2]));
    assert_eq!(energy, 2);
    assert_eq!(left, [[true, false, true, true, true]; 2]);
}

#[test]
fn paying_part_of_the_energy_gained_destroys_up_to_that_mana_value() {
    let (_, energy, left) = pay_any(1, 0, Some(1));
    assert_eq!(energy, 1);
    assert_eq!(left, [[true, false, false, true, true]; 2]);
}

#[test]
fn paying_all_the_energy_gained_destroys_up_to_that_mana_value() {
    let (_, energy, left) = pay_any(1, 0, Some(2));
    assert_eq!(energy, 0);
    assert_eq!(left, [[true, false, false, false, true]; 2]);
}

#[test]
fn energy_from_before_adds_to_what_can_be_paid() {
    let (offered, energy, left) = pay_any(1, 1, Some(3));
    assert_eq!(offered, Some(vec![0, 1, 2, 3]));
    assert_eq!(energy, 0);
    // Lands are none of the swept types, whatever their mana value.
    assert_eq!(left, [[true, false, false, false, false]; 2]);
}

#[test]
fn a_player_without_energy_is_not_asked_and_pays_zero() {
    let (offered, energy, left) = pay_any(2, 0, None);
    assert_eq!(offered, None);
    assert_eq!(energy, 0);
    assert_eq!(left, [[true, false, true, true, true]; 2]);
    let (_, _, kept) = pay_any(2, 1, Some(1));
    assert_ne!(kept, [ALL_LEFT; 2]);
}

#[test]
fn any_amount_of_energy_renders_with_the_amount_paid() {
    let rendered = vellum_card::render::render(&ENERGY_FIELD);
    assert!(
        rendered.contains(
            "You get {E}{E}, then you may pay any amount of {E}. Destroy each artifact, creature, \
             and enchantment with mana value less than or equal to the amount of {E} paid this way."
        ),
        "{rendered}"
    );
}
