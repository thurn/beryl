//! Announced noncombat damage shares survive changes to the legality of targets.

use beryl_card::effect::build::deal_divided;
use beryl_card::phrases::when_enters;
use beryl_card::{
    Ability, Amount, CardDef, Effect, Face, Filter, Modal, Mode, Objects, Purpose, SpecIx,
    TargetSpec, Types,
};

use super::LAND;
use super::cast::{Game, cast};
use crate::replacement::event::Sink;
use crate::state::{TargetPlace, Zone};
use crate::zone::Place;
use crate::{CardTable, Choice, Decision, DecisionKind, Decklist, Opt, Profile, Slot};

const CREATURE: Face = Face {
    types: Types::CREATURE,
    power: Some(1),
    toughness: Some(5),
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
    ..Face::EMPTY
};
static ZERO_OR_MORE: CardDef = card("Test Any Number Divider", &ANY_NUMBER_SPELL);
static FIRST: CardDef = card("Test First Recipient", &CREATURE);
static SECOND: CardDef = card("Test Second Recipient", &CREATURE);
static THIRD: CardDef = card("Test Third Recipient", &CREATURE);
static FOURTH: CardDef = card("Test Fourth Recipient", &CREATURE);
const INSTANT: Face = Face {
    types: Types::INSTANT,
    ..Face::EMPTY
};
static SPELL: CardDef = card(
    "Test Modal Divider",
    &Face {
        abilities: &[Ability::modal(&Modal {
            choose: 2,
            repeat: false,
            modes: &[
                Mode {
                    effect: &Effect::GainLife {
                        player: beryl_card::Players::Target(SpecIx::new(0)),
                        amount: Amount::Fixed(1),
                    },
                    targets: &[TargetSpec::player()],
                },
                Mode {
                    effect: &deal_divided(4),
                    targets: &[TargetSpec::creature().range(1, 4)],
                },
            ],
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
]);
const DECK: &Decklist = &[
    (32, "Test Land"),
    (1, SOURCE.name),
    (1, ZERO_OR_MORE.name),
    (1, FIRST.name),
    (1, SECOND.name),
    (1, THIRD.name),
    (1, FOURTH.name),
    (1, SPELL.name),
    (1, COPY.name),
];

const fn card(name: &'static str, face: &'static Face) -> CardDef {
    CardDef {
        name,
        shape: beryl_card::definition::Shape::Single,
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
        assert_eq!(decision.prompt.count, remaining);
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
        Err(crate::fixed::Full)
    );

    let mut wide = game.s.widen();
    let mut sink = Sink::off();
    wide.announce_damage_share(TargetPlace::FIRST, 2).unwrap();
    assert!(wide.take_ability_off_stack(&mut sink, 2).is_some());
    assert_eq!(wide.stack_damage_shares(0)[0], 3);
    assert_eq!(wide.stack_damage_shares(2)[0], 2);
    assert_eq!(wide.stack_damage_shares(3)[0], 1);
    let (_, shares) = wide.pop_resolving_entry(&game.t);
    assert_eq!(shares[0], 2);
    assert_eq!(wide.stack_damage_shares(wide.stack().len())[0], 0);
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
