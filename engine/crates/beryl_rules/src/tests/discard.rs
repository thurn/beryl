//! Discarding a card chosen by another player, choosing how many to discard, and random discard.

use beryl_card::effect::build::{
    cards_in, choose, discard_at_random, discard_cards, discard_up_to, each_player, gain_life,
    hand_of, if_then, if_you_do, nonland, reveal, sequence, target_player, that_many, those, you,
};

use super::cast::{Game, cast, index_of};
use super::{LAND, SPELL_A, SPELL_B};
use crate::card::{
    Ability, Amount, CardDef, Effect, Face, ManaCost, Prompt, Purpose, TargetSpec, Trigger, Types,
};
use crate::chance::{Chance, Random};
use crate::replacement::event::{Event, Reason};
use crate::state::Zone;
use crate::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile, Scratch};
use beryl_kernel::{CardId as _, Observation};

static HAND_ATTACK: CardDef = beryl_card::definition::card(
    "Test Hand Attack",
    &[Face::EMPTY
        .types(Types::SORCERY)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::opponent())
            .effect(&sequence(&[
                reveal(hand_of(&target_player())),
                choose(
                    you(),
                    cards_in(Zone::Hand, &target_player(), nonland()),
                    Prompt::new(Purpose::Choose).most(1),
                ),
                discard_cards(those()),
                gain_life(you(), 1),
            ]))])],
);

static LOOT: CardDef = beryl_card::definition::card(
    "Test Optional Discard",
    &[Face::EMPTY
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&sequence(&[
            discard_up_to(you(), 2),
            if_then(
                if_you_do(),
                &sequence(&[
                    Effect::Draw {
                        player: you(),
                        count: that_many(),
                    },
                    gain_life(you(), 1),
                ]),
            ),
        ]))])],
);

static WATCHER: CardDef = beryl_card::definition::card(
    "Test Discard Watcher",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[
            Ability::triggered(&Trigger::discards(each_player())).effect(&gain_life(you(), 2))
        ])],
);

static RANDOM_DISCARD: CardDef = beryl_card::definition::card(
    "Test Random Discard",
    &[Face::EMPTY
        .cost(ManaCost::X)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::opponent())
            .effect(&discard_at_random(target_player(), Amount::X))])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &SPELL_A,
    &SPELL_B,
    &HAND_ATTACK,
    &LOOT,
    &WATCHER,
    &RANDOM_DISCARD,
]);
const DECK: &Decklist = &[
    (12, LAND.name),
    (1, SPELL_A.name),
    (1, SPELL_B.name),
    (1, HAND_ATTACK.name),
    (1, LOOT.name),
    (1, WATCHER.name),
    (1, RANDOM_DISCARD.name),
];

#[test]
fn a_card_the_other_player_chooses_is_discarded_by_its_owner() {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let (me, them) = (game.me, game.them);
    game.give(me, WATCHER.name, Zone::Battlefield);
    let spell = game.give(me, HAND_ATTACK.name, Zone::Hand);
    let chosen = game.give(them, SPELL_A.name, Zone::Hand);
    let other = game.give(them, SPELL_B.name, Zone::Hand);
    let land = game.give(them, LAND.name, Zone::Hand);

    game.pick(cast(spell));
    game.pass_both();
    let decision = game.current();
    assert_eq!(decision.kind, DecisionKind::ChooseObject);
    assert_eq!(decision.player, me);
    assert_eq!(decision.len(), 2);
    game.pick_object(chosen);

    assert_eq!(game.s.object(chosen).zone(), Zone::Graveyard);
    assert_eq!(game.s.object(other).zone(), Zone::Hand);
    assert_eq!(game.s.object(land).zone(), Zone::Hand);
    assert_eq!(game.s.player(me).life(), 21);

    let [trigger] = game.s.stack() else {
        panic!("expected one discard trigger");
    };
    let info = trigger.info().unwrap();
    assert_eq!(info.player(), them);
    assert_eq!(info.object.unwrap().slot, chosen);
}

#[test]
fn no_eligible_card_means_no_discard_and_the_effect_continues() {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let (me, them) = (game.me, game.them);
    game.give(me, WATCHER.name, Zone::Battlefield);
    let spell = game.give(me, HAND_ATTACK.name, Zone::Hand);
    let land = game.give(them, LAND.name, Zone::Hand);
    game.pick(cast(spell));
    game.pass_both();
    assert!(!game.is_paused());
    assert!(game.s.stack().is_empty());
    assert_eq!(game.s.object(land).zone(), Zone::Hand);
    assert_eq!(game.s.player(me).life(), 21);
}

#[test]
fn discarding_up_to_two_draws_the_number_discarded_and_triggers_for_each() {
    for n in 0..=2 {
        let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
        let me = game.me;
        game.give(me, WATCHER.name, Zone::Battlefield);
        let spell = game.give(me, LOOT.name, Zone::Hand);
        let candidates =
            [SPELL_A.name, SPELL_B.name, LAND.name].map(|name| game.give(me, name, Zone::Hand));
        let draws: Vec<_> = game.s.library(me).iter().rev().copied().take(2).collect();

        game.pick(cast(spell));
        game.pass_both();
        for &card in &candidates[..n] {
            let decision = game.current();
            assert_eq!(decision.kind, DecisionKind::ChooseUpTo);
            assert_eq!(decision.prompt.purpose, Purpose::Discard);
            assert_eq!(decision.prompt.count, 2);
            assert!(index_of(&decision, Opt::Done).is_some());
            game.pick(Opt::Object(card));
            if game.is_paused() {
                assert_eq!(game.s.object(card).zone(), Zone::Hand);
            }
        }
        if n < 2 {
            game.pick(Opt::Done);
        }

        for (index, card) in candidates.into_iter().enumerate() {
            let expected = if index < n {
                Zone::Graveyard
            } else {
                Zone::Hand
            };
            assert_eq!(game.s.object(card).zone(), expected);
        }
        for (index, card) in draws.into_iter().enumerate() {
            let expected = if index < n { Zone::Hand } else { Zone::Library };
            assert_eq!(game.s.object(card).zone(), expected);
        }
        assert_eq!(game.s.player(me).life(), if n == 0 { 20 } else { 21 });
        if n == 2 {
            assert_eq!(game.current().kind, DecisionKind::TriggerOrder);
            game.choose(Choice(0));
        }
        assert_eq!(game.s.stack().len(), n);
        for &card in &candidates[..n] {
            assert!(game.s.stack().iter().any(|entry| {
                let info = entry.info().unwrap();
                info.player() == me && info.object.unwrap().slot == card
            }));
        }
    }
}

fn random_discard(seed: u64, x: u8) -> Vec<usize> {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    game.s.reseed(seed);
    let (me, them) = (game.me, game.them);
    let spell = game.give(me, RANDOM_DISCARD.name, Zone::Hand);
    let hand =
        [SPELL_A.name, SPELL_B.name, LAND.name].map(|name| game.give(them, name, Zone::Hand));
    for _ in 0..5 {
        game.give(me, LAND.name, Zone::Battlefield);
    }
    assert!(hand.iter().all(|&slot| !game.s.knows(me, slot)));

    game.pick(cast(spell));
    game.pick(Opt::Number(x));
    game.x = Scratch::recording();
    game.x.events.set_chance(Some(Chance::default()));
    game.pass_both();
    assert!(!game.is_paused());

    let cards: Vec<_> = game
        .x
        .events
        .drain_tagged()
        .filter_map(|tagged| match tagged.event {
            Event::ZoneChange {
                object,
                from: Zone::Hand,
                to: Zone::Graveyard,
                reason: Reason::RandomDiscard,
                ..
            } => Some((object.slot, tagged.tag.together)),
            _ => None,
        })
        .collect();
    assert_eq!(cards.len(), usize::from(x).min(hand.len()));
    assert!(
        cards
            .iter()
            .enumerate()
            .all(|(i, &(_, joined))| joined == (i > 0))
    );
    let picks = game.x.events.take_chance().unwrap().take();
    let observed = Observation::new(&game.s, me);
    let expected: Vec<_> = cards
        .iter()
        .map(|&(slot, _)| Random::Pick {
            owner: them,
            card: observed.card(slot).unwrap().wide(),
        })
        .collect();
    assert_eq!(picks, expected);

    for slot in hand {
        let discarded = cards.iter().any(|&(card, _)| card == slot);
        assert_eq!(game.s.knows(me, slot), discarded);
        assert_eq!(
            game.s.object(slot).zone(),
            if discarded {
                Zone::Graveyard
            } else {
                Zone::Hand
            }
        );
    }
    cards
        .iter()
        .map(|&(slot, _)| hand.iter().position(|&card| card == slot).unwrap())
        .collect()
}

#[test]
fn random_discard_uses_x_and_moves_one_group_in_pick_order() {
    assert!(random_discard(5, 0).is_empty());
    assert_eq!(random_discard(5, 2), random_discard(5, 2));
    assert_eq!(random_discard(5, 5).len(), 3);
}

#[test]
fn each_card_has_an_equal_chance_to_be_discarded_at_random() {
    let mut frequencies = [0; 3];
    for seed in 0..200 {
        frequencies[random_discard(seed, 1)[0]] += 1;
    }
    assert!(
        frequencies.iter().all(|n| (40..=95).contains(n)),
        "{frequencies:?}"
    );
}
