//! Announced noncombat damage shares survive changes to the legality of targets.

use vellum_card::effect::build::{deal_divided, sequence};
use vellum_card::phrases::when_enters;
use vellum_card::{
    Ability, Amount, CardDef, Effect, Face, Filter, Modal, Mode, Objects, Players, Purpose,
    Recipients, SpecIx, TargetSpec, Types,
};

use super::LAND;
use super::cast::{Game, cast, object_index};
use crate::facade::ids::SlotId as _;
use crate::facade::layout::Large;
use crate::facade::replacement::event::Sink;
use crate::facade::state::{CounterKind, TargetPlace, Zone};
use crate::facade::zone::Place;
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, Opt, Outcome, Profile, Replay, Scratch,
    Slot, StallReason, apply,
};

const CREATURE: Face = Face {
    types: Types::CREATURE,
    power: Some(1),
    toughness: Some(5),
    has_mana_cost: true,
    ..Face::EMPTY
};
const DIVIDES: Face = Face {
    abilities: &[when_enters(&deal_divided(4)).target(
        &TargetSpec::permanent(Filter::AnyOf(&[
            Filter::Types(Types::CREATURE),
            Filter::Types(Types::PLANESWALKER),
        ]))
        .range(1, 4),
    )],
    ..CREATURE
};
static SOURCE: CardDef = card("Test Divider", &DIVIDES);
const ANY_NUMBER_SPELL: Face = Face {
    types: Types::INSTANT,
    abilities: &[Ability::spell()
        .target(
            &TargetSpec::permanent(Filter::AnyOf(&[
                Filter::Types(Types::CREATURE),
                Filter::Types(Types::PLANESWALKER),
            ]))
            .range(0, 4),
        )
        .effect(&deal_divided(4))],
    has_mana_cost: true,
    ..Face::EMPTY
};
static ZERO_OR_MORE: CardDef = card("Test Any Number Divider", &ANY_NUMBER_SPELL);
static FIRST: CardDef = card("Test First Recipient", &CREATURE);
static SECOND: CardDef = card("Test Second Recipient", &CREATURE);
static THIRD: CardDef = card("Test Third Recipient", &CREATURE);
static FOURTH: CardDef = card("Test Fourth Recipient", &CREATURE);
const INSTANT: Face = Face {
    types: Types::INSTANT,
    has_mana_cost: true,
    ..Face::EMPTY
};
static SPELL: CardDef = card(
    "Test Modal Divider",
    &Face {
        abilities: &[Ability::modal(&Modal {
            tiered: false,
            choose: 2,
            repeat: false,
            extra: None,
            modes: &[
                Mode::new(
                    &Effect::GainLife {
                        player: vellum_card::Players::Target(SpecIx::new(0)),
                        amount: Amount::Fixed(1),
                    },
                    &[TargetSpec::player()],
                ),
                Mode::new(&deal_divided(4), &[TargetSpec::creature().range(1, 4)]),
            ],
            spree: false,
        })],
        ..INSTANT
    },
);
static COPY: CardDef = card(
    "Test Copy",
    &Face {
        abilities: &[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&Effect::CopySpell {
                spells: Objects::Target(SpecIx::new(0)),
                count: Amount::Fixed(1),
                except: None,
                new_targets: false,
            })],
        ..INSTANT
    },
);
static TEN_POINTS: CardDef = card(
    "Test Ten-Point Divider",
    &Face {
        abilities: &[Ability::spell()
            .target(&TargetSpec::creature().range(1, 10))
            .effect(&deal_divided(10))],
        ..INSTANT
    },
);
static TEN_POINTS_AND_LIFE: CardDef = card(
    "Test Ten-Point Divider and Life Gain",
    &Face {
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::player(), TargetSpec::creature().range(1, 10)])
            .effect(&sequence(&[
                Effect::GainLife {
                    player: Players::Target(SpecIx::new(0)),
                    amount: Amount::Fixed(1),
                },
                Effect::DealDamage {
                    to: Recipients::Divided {
                        spec: SpecIx::new(1),
                        total: 10,
                    },
                    amount: Amount::Fixed(10),
                },
            ]))],
        ..INSTANT
    },
);
static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &SOURCE,
    &ZERO_OR_MORE,
    &FIRST,
    &SECOND,
    &THIRD,
    &FOURTH,
    &SPELL,
    &COPY,
    &TEN_POINTS,
    &TEN_POINTS_AND_LIFE,
]);
const DECK: &Decklist = &[
    (21, "Test Land"),
    (1, SOURCE.name),
    (1, ZERO_OR_MORE.name),
    (10, FIRST.name),
    (1, SECOND.name),
    (1, THIRD.name),
    (1, FOURTH.name),
    (1, SPELL.name),
    (1, COPY.name),
    (1, TEN_POINTS.name),
    (1, TEN_POINTS_AND_LIFE.name),
];

const fn card(name: &'static str, face: &'static Face) -> CardDef {
    CardDef {
        name,
        shape: vellum_card::definition::Shape::Single,
        tokens: &[],
        faces: std::slice::from_ref(face),
    }
}

fn announcing(count: u8) -> (Game, [Slot; 4]) {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let targets = [&FOURTH, &SECOND, &FIRST, &THIRD]
        .map(|card| game.give(game.them, card.name, Zone::Battlefield));
    let creature = game.give(game.me, SOURCE.name, Zone::Hand);
    game.pick(cast(creature));
    game.pass_both();
    let decision = game.decide();
    assert_eq!(decision.kind, DecisionKind::TargetCount);
    assert_eq!(numbers(&decision), [1, 2, 3, 4]);
    game.pick(Opt::Number(count));
    for &target in &targets[..usize::from(count)] {
        game.pick_object(target);
    }
    (game, targets)
}

fn numbers(decision: &Decision) -> Vec<u8> {
    (0..decision.len())
        .map(|i| {
            let Some(Opt::Number(n)) = decision.candidates.option(Choice(i as u16)) else {
                panic!("expected a number in {decision:?}");
            };
            n
        })
        .collect()
}

fn choose_shares(game: &mut Game, shares: &[u8]) {
    let mut remaining = 4;
    for (index, &share) in shares.iter().enumerate() {
        let following = u8::try_from(shares.len() - index - 1).unwrap();
        let most = remaining - following;
        if following == 0 || most == 1 {
            break;
        }
        let decision = game.decide();
        assert_eq!(decision.player, game.me);
        assert_eq!(decision.prompt.purpose, Purpose::DivideDamage);
        assert_eq!(decision.prompt.count, u16::from(remaining));
        assert_eq!(numbers(&decision), (1..=most).collect::<Vec<_>>());
        game.pick(Opt::Number(share));
        remaining -= share;
    }
    assert_eq!(game.current().kind, DecisionKind::Priority);
}

#[test]
fn an_enter_trigger_offers_every_positive_split_of_four() {
    for shares in [
        &[4][..],
        &[1, 3],
        &[2, 2],
        &[3, 1],
        &[1, 1, 2],
        &[1, 2, 1],
        &[2, 1, 1],
        &[1, 1, 1, 1],
    ] {
        let (mut game, targets) = announcing(u8::try_from(shares.len()).unwrap());
        choose_shares(&mut game, shares);
        game.pass_both();
        let actual = targets.map(|slot| game.s.object(slot).damage());
        assert_eq!(&actual[..shares.len()], shares);
        assert!(actual[shares.len()..].iter().all(|&damage| damage == 0));
    }
}

#[test]
fn an_illegal_damage_target_loses_its_share() {
    for all_illegal in [false, true] {
        let (mut game, [first, second, third, untouched]) = announcing(3);
        choose_shares(&mut game, &[2, 1, 1]);
        for slot in [first, second, third]
            .into_iter()
            .take(if all_illegal { 3 } else { 1 })
        {
            game.s
                .move_object(&mut Sink::off(), slot, Zone::Graveyard, Place::Top)
                .unwrap();
        }
        game.pass_both();
        assert!(game.s.stack().is_empty());
        let damage = [first, second, third, untouched].map(|slot| game.s.object(slot).damage());
        assert_eq!(
            damage,
            if all_illegal {
                [0, 0, 0, 0]
            } else {
                [0, 1, 1, 0]
            }
        );
    }
}

#[test]
fn copying_a_modal_spell_keeps_its_announced_damage_shares() {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let spell = game.give(game.me, SPELL.name, Zone::Hand);
    let copy = game.give(game.them, COPY.name, Zone::Hand);
    let first = game.give(game.them, FIRST.name, Zone::Battlefield);
    let second = game.give(game.them, SECOND.name, Zone::Battlefield);
    game.give(game.them, THIRD.name, Zone::Battlefield);
    game.pick(cast(spell));
    game.pick(Opt::Number(0));
    game.pick(Opt::Player(game.me));
    game.pick(Opt::Number(2));
    game.pick_object(first);
    game.pick_object(second);
    choose_shares(&mut game, &[3, 1]);

    let priority = game.current();
    assert_eq!(priority.player, game.me);
    game.choose(Choice(0));
    game.pick(cast(copy));
    assert_eq!(game.s.stack().len(), 2);
    game.pass_both();
    game.pass_both();

    assert_eq!(game.s.object(first).damage(), 3);
    assert_eq!(game.s.object(second).damage(), 1);
    assert!(
        game.s
            .stack()
            .iter()
            .any(|entry| entry.spell().is_some_and(|r| r.slot == spell))
    );
}

#[test]
fn share_rows_follow_stack_entries_when_the_state_widens_and_an_entry_leaves() {
    let (mut game, _) = announcing(2);
    choose_shares(&mut game, &[3, 1]);
    let mut sink = Sink::off();
    let entry = game.s.stack()[0];

    for position in 1..8 {
        game.s.put_on_stack(&mut sink, entry).unwrap();
        let first = if position == 3 { 2 } else { 1 };
        game.s
            .announce_damage_share(TargetPlace::FIRST, first)
            .unwrap();
    }
    game.s.put_on_stack(&mut sink, entry).unwrap();
    assert_eq!(
        game.s.announce_damage_share(TargetPlace::FIRST, 2),
        Err(crate::facade::fixed::Full::here())
    );

    let mut wide = game.s.widen();
    let mut sink = Sink::off();
    wide.announce_damage_share(TargetPlace::FIRST, 2).unwrap();
    assert!(wide.take_ability_off_stack(&mut sink, 2).is_some());
    assert_eq!(wide.stack_damage_shares(0).get(TargetPlace::FIRST), 3);
    assert_eq!(wide.stack_damage_shares(2).get(TargetPlace::FIRST), 2);
    assert_eq!(wide.stack_damage_shares(3).get(TargetPlace::FIRST), 1);
    let (_, shares) = wide.pop_resolving_entry(&game.t);
    assert_eq!(shares.get(TargetPlace::FIRST), 2);
    assert_eq!(
        wide.stack_damage_shares(wide.stack().len())
            .get(TargetPlace::FIRST),
        0
    );
}

#[test]
fn divided_damage_with_zero_minimum_allows_zero_targets() {
    // Choosing zero targets when legal targets exist skips target selection and division.
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let target = game.give(game.them, FIRST.name, Zone::Battlefield);
    let spell = game.give(game.me, ZERO_OR_MORE.name, Zone::Hand);
    game.pick(cast(spell));
    let decision = game.decide();
    assert_eq!(decision.kind, DecisionKind::TargetCount);
    assert_eq!(numbers(&decision), [0, 1]);
    game.pick(Opt::Number(0));
    assert_eq!(game.current().kind, DecisionKind::Priority);
    game.pass_both();
    assert_eq!(game.s.object(target).damage(), 0);
    assert_eq!(game.s.object(spell).zone(), Zone::Graveyard);

    // With no legal targets on the battlefield, the spell is still castable with zero targets
    // and goes straight to priority without asking for a target count.
    let mut empty = Game::with(&CARDS, DECK, Profile::EXACT);
    let spell = empty.give(empty.me, ZERO_OR_MORE.name, Zone::Hand);
    empty.pick(cast(spell));
    assert_eq!(empty.current().kind, DecisionKind::Priority);
    empty.pass_both();
    assert_eq!(empty.s.object(spell).zone(), Zone::Graveyard);
}

#[test]
fn divided_damage_resolves_after_the_ninth_target_widens_the_game() {
    for (count, illegal, player_first) in [
        (9, None, false),
        (9, Some(7), false),
        (9, Some(8), false),
        (10, None, false),
        (10, Some(9), false),
        // An earlier spec puts the eighth creature's chosen share at stack target index 8.
        (9, None, true),
        (9, Some(7), true),
    ] {
        let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
        // Different counter totals keep the engine from collapsing interchangeable targets.
        let targets: [Slot; 10] = std::array::from_fn(|i| {
            let slot = game.give(game.them, FIRST.name, Zone::Battlefield);
            game.s
                .board()
                .set_counters(slot, CounterKind::PlusOne, u8::try_from(i).unwrap())
                .unwrap();
            slot
        });
        let divider = if player_first {
            &TEN_POINTS_AND_LIFE
        } else {
            &TEN_POINTS
        };
        let spell = game.give(game.me, divider.name, Zone::Hand);
        game.pick(cast(spell));
        if player_first {
            game.pick(Opt::Player(game.me));
        }
        game.pick(Opt::Number(count));

        let narrow_picks = 8 - usize::from(player_first);
        for &target in &targets[..narrow_picks] {
            game.pick_object(target);
        }

        let ninth = object_index(&game.current(), targets[narrow_picks])
            .expect("the ninth target is offered");
        let before = game.s;
        apply(&mut game.s, &game.t, &mut game.x, &mut Replay, ninth);
        assert_eq!(
            game.s.outcome(),
            Some(Outcome::Stalled(StallReason::Capacity))
        );

        // The session retries the same answer from the state before it ran out of room.
        let mut wide = before.widen();
        let mut scratch = Scratch::<Large>::new();
        apply(&mut wide, &game.t, &mut scratch, &mut Replay, ninth);
        assert_eq!(wide.stack()[0].targets.len(), 9);

        let targets = targets.map(|target| target.to().unwrap());
        for &target in &targets[narrow_picks + 1..usize::from(count)] {
            let decision =
                crate::facade::engine::decision(&wide, &game.t, &mut scratch.events).unwrap();
            let pick = (0..decision.len())
                .map(|i| Choice(u16::try_from(i).unwrap()))
                .find(|&c| decision.candidates.object(c) == Some(target))
                .expect("the remaining target is offered");
            apply(&mut wide, &game.t, &mut scratch, &mut Replay, pick);
        }
        if count == 9 {
            for i in 0..8 {
                let decision =
                    crate::facade::engine::decision(&wide, &game.t, &mut scratch.events).unwrap();
                assert_eq!(decision.prompt.purpose, Purpose::DivideDamage);
                assert_eq!(decision.len(), 2);
                apply(
                    &mut wide,
                    &game.t,
                    &mut scratch,
                    &mut Replay,
                    Choice(u16::from(i == 7)),
                );
            }
        }
        assert_eq!(
            wide.stack()[0].targets.len(),
            usize::from(count) + usize::from(player_first)
        );
        let life = wide.player(game.me).life();
        if let Some(i) = illegal {
            wide.move_object(&mut Sink::off(), targets[i], Zone::Graveyard, Place::Top)
                .unwrap();
        }
        for _ in 0..2 {
            crate::facade::continuous::layers::refresh(&mut wide, &game.t, &mut scratch.events)
                .unwrap();
            let decision =
                crate::facade::engine::decision(&wide, &game.t, &mut scratch.events).unwrap();
            assert_eq!(decision.kind, DecisionKind::Priority);
            apply(&mut wide, &game.t, &mut scratch, &mut Replay, Choice(0));
        }

        assert!(wide.stack().is_empty());
        assert_eq!(wide.object(spell.to().unwrap()).zone(), Zone::Graveyard);
        assert_eq!(wide.player(game.me).life(), life + i64::from(player_first));
        let expected = std::array::from_fn(|i| {
            if i >= usize::from(count) || illegal == Some(i) {
                0
            } else {
                1 + u64::from(count == 9 && i == 7)
            }
        });
        assert_eq!(targets.map(|slot| wide.object(slot).damage()), expected);
    }
}
