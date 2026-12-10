//! "Whenever you gain life" (`TriggerEvent::GainsLife`): once for each life gain event
//! (CR 119.9), and each source with lifelink that deals damage is one event, however many
//! recipients it deals damage to at once (CR 702.15e).
//!
//! The listener puts a +1/+1 counter on itself and makes each opponent lose "that much" life,
//! so its counters show how many times it triggered and the opponent's life total for how much.

use vellum_card::effect::build::{add_counters, sequence};
use vellum_card::{
    Ability, Amount, CardDef, CounterKind, Effect, Face, Governed, Keywords, Objects, PlayerRules,
    Players, Recipients, RuleChange, Trigger, Types, When,
};

use super::LAND;
use super::cast::{Game, cast};
use super::events::resolve_all;
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile, TurnStep};

/// A creature card of the test pool, with its keywords and abilities.
macro_rules! creature {
    ($name:expr, $power:expr, $toughness:expr, $keywords:expr, $abilities:expr $(,)?) => {
        vellum_card::definition::card(
            $name,
            &[Face {
                types: Types::CREATURE,
                power: Some($power),
                toughness: Some($toughness),
                keywords: $keywords,
                abilities: $abilities,
                ..Face::EMPTY
            }],
        )
    };
}

/// "Whenever you gain life, put a +1/+1 counter on this creature and each opponent loses that
/// much life."
static LISTENER: CardDef = creature!(
    "Test Pridemate",
    0,
    9,
    Keywords::NONE,
    &[
        Ability::triggered(&Trigger::YOU_GAIN_LIFE).effect(&sequence(&[
            add_counters(Objects::This, CounterKind::PlusOne, 1),
            Effect::LoseLife {
                player: Players::EachOpponent,
                amount: Amount::Carried,
            },
        ]))
    ],
);
/// "Whenever an opponent gains life, put a +1/+1 counter on this creature."
static WATCHER: CardDef = creature!(
    "Test Watcher",
    0,
    9,
    Keywords::NONE,
    &[
        Ability::triggered(&const { Trigger::gains_life(Players::EachOpponent) })
            .effect(&add_counters(Objects::This, CounterKind::PlusOne, 1))
    ],
);
static LIFELINKER: CardDef = creature!("Test Lifelinker", 2, 2, Keywords::LIFELINK, &[]);
static FIRST_LIFELINKER: CardDef = creature!(
    "Test First Lifelinker",
    3,
    3,
    Keywords::LIFELINK.union(Keywords::FIRST_STRIKE),
    &[],
);
static TRAMPLER: CardDef = creature!(
    "Test Trampler",
    6,
    6,
    Keywords::LIFELINK.union(Keywords::TRAMPLE),
    &[],
);
static BEAR: CardDef = creature!("Test Bear", 2, 2, Keywords::NONE, &[]);
/// "Players can't gain life."
static LOCK: CardDef = vellum_card::definition::card(
    "Test Life Lock",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::Player(PlayerRules::CANT_GAIN_LIFE),
            when: When::AsUsual,
        })])],
);
/// A sorcery with lifelink: "This spell deals 1 damage to each opponent and each creature."
static PYRE: CardDef = vellum_card::definition::card(
    "Test Pyre",
    &[Face {
        has_mana_cost: true,
        types: Types::SORCERY,
        keywords: Keywords::LIFELINK,
        abilities: &[Ability::spell().effect(&Effect::DealDamage {
            to: Recipients::Both(
                Players::EachOpponent,
                Objects::All {
                    zone: vellum_card::Zone::Battlefield,
                    filter: vellum_card::Filter::Types(Types::CREATURE),
                },
            ),
            amount: Amount::Fixed(1),
        })],
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &LISTENER,
    &WATCHER,
    &LIFELINKER,
    &FIRST_LIFELINKER,
    &TRAMPLER,
    &BEAR,
    &LOCK,
    &PYRE,
]);

const DECK: &Decklist = &[
    (20, LAND.name),
    (1, LISTENER.name),
    (1, WATCHER.name),
    (2, LIFELINKER.name),
    (1, FIRST_LIFELINKER.name),
    (1, TRAMPLER.name),
    (4, BEAR.name),
    (1, LOCK.name),
    (1, PYRE.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn mine(g: &mut Game, name: &str) -> Slot {
    g.give(g.me, name, Zone::Battlefield)
}

fn theirs(g: &mut Game, name: &str) -> Slot {
    g.give(g.them, name, Zone::Battlefield)
}

fn counters(g: &Game, slot: Slot) -> u64 {
    u64::from(g.s.counters_of(slot, CounterKind::PlusOne))
}

/// Plays this turn's combat: the active player attacks with `attackers`, each pair of
/// `blocks` is a blocker and the attacker it blocks, an attacker's damage is lethal damage to
/// each of its blockers in turn, and every other question takes its first answer, until the
/// postcombat main phase with every trigger resolved.
fn fight(g: &mut Game, attackers: &[Slot], blocks: &[(Slot, Slot)]) {
    let mut attacking = attackers.iter();
    let mut blocking = blocks.iter();
    let mut block_target = None;
    loop {
        let d = g.decide();
        if g.s.turn().step() == TurnStep::PostcombatMain
            && g.s.stack().is_empty()
            && g.s.triggers().is_empty()
        {
            return;
        }
        let named = |g: &Game, wanted: Slot| {
            let name = g.s.definition_name(&g.t, wanted);
            (0..d.len() as u16)
                .map(Choice)
                .find(|&c| {
                    d.candidates
                        .option(c)
                        .and_then(|opt| match opt {
                            Opt::Attack { slot, .. } | Opt::Block(slot) => Some(slot),
                            _ => None,
                        })
                        .is_some_and(|slot| g.s.definition_name(&g.t, slot) == name)
                })
                .unwrap_or_else(|| panic!("{name} not offered in {d:?}"))
        };
        match d.kind {
            DecisionKind::Attacker => match attacking.next() {
                Some(&slot) => {
                    let c = named(g, slot);
                    g.choose(c);
                }
                None => g.pick(Opt::Done),
            },
            DecisionKind::Blocker => match blocking.next() {
                Some(&(blocker, attacker)) => {
                    block_target = Some(attacker);
                    let c = named(g, blocker);
                    g.choose(c);
                }
                None => g.pick(Opt::Done),
            },
            DecisionKind::BlockTarget => g.pick_object(block_target.expect("a blocker chosen")),
            // Lethal damage to each blocker in turn, and the rest to what is left.
            DecisionKind::DamageDivision => {
                let lethal = (0..d.len() as u16)
                    .map(Choice)
                    .find(|&c| matches!(d.candidates.option(c), Some(Opt::Lethal(_))));
                g.choose(lethal.unwrap_or(Choice(0)));
            }
            _ => g.choose(Choice(0)),
        }
    }
}

/// Makes `player` gain `amount` life outside combat, as an effect does.
fn gain(g: &mut Game, player: Seat, amount: i16) {
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    crate::facade::game::life::gain(&mut game, player, amount).unwrap();
}

#[test]
fn two_unblocked_lifelink_attackers_trigger_twice() {
    let mut g = game();
    let listener = mine(&mut g, LISTENER.name);
    let first = mine(&mut g, LIFELINKER.name);
    let second = mine(&mut g, LIFELINKER.name);
    fight(&mut g, &[first, second], &[]);
    assert_eq!(counters(&g, listener), 2);
    assert_eq!(g.s.player(g.me).life(), 24);
    assert_eq!(g.s.player(g.them).life(), 20 - 4 - 2 - 2);
}

#[test]
fn a_lifelink_attacker_blocked_by_two_creatures_triggers_once_for_the_total() {
    let mut g = game();
    let listener = mine(&mut g, LISTENER.name);
    let trampler = mine(&mut g, TRAMPLER.name);
    let first = theirs(&mut g, BEAR.name);
    let second = theirs(&mut g, BEAR.name);
    fight(
        &mut g,
        &[trampler],
        &[(first, trampler), (second, trampler)],
    );
    assert_eq!(
        counters(&g, listener),
        1,
        "one source is one life gain event"
    );
    assert_eq!(g.s.player(g.me).life(), 26);
    // Lethal damage to each Bear, the remaining two trampled over, then the trigger's six.
    assert_eq!(g.s.player(g.them).life(), 20 - 2 - 6);
    assert_eq!(g.s.object(first).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(second).zone(), Zone::Graveyard);
}

#[test]
fn first_strike_and_regular_lifelink_damage_trigger_once_each() {
    let mut g = game();
    let listener = mine(&mut g, LISTENER.name);
    let first = mine(&mut g, FIRST_LIFELINKER.name);
    let second = mine(&mut g, LIFELINKER.name);
    fight(&mut g, &[first, second], &[]);
    assert_eq!(counters(&g, listener), 2, "two combat damage steps");
    assert_eq!(g.s.player(g.them).life(), 20 - 5 - 3 - 2);
}

#[test]
fn gaining_zero_life_triggers_nothing() {
    let mut g = game();
    let listener = mine(&mut g, LISTENER.name);
    let me = g.me;
    gain(&mut g, me, 0);
    assert!(g.s.triggers().is_empty(), "no life gain event happened");
    gain(&mut g, me, 3);
    assert_eq!(g.s.triggers().len(), 1);
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(counters(&g, listener), 1);
    assert_eq!(g.s.player(g.them).life(), 17);
}

#[test]
fn an_opponents_gain_triggers_an_opponent_trigger_and_not_a_you_trigger() {
    let mut g = game();
    let listener = mine(&mut g, LISTENER.name);
    let watcher = mine(&mut g, WATCHER.name);
    let them = g.them;
    gain(&mut g, them, 4);
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(counters(&g, listener), 0);
    assert_eq!(counters(&g, watcher), 1);
}

#[test]
fn a_player_who_cant_gain_life_gains_none_and_triggers_nothing() {
    let mut g = game();
    let listener = mine(&mut g, LISTENER.name);
    theirs(&mut g, LOCK.name);
    let linker = mine(&mut g, LIFELINKER.name);
    fight(&mut g, &[linker], &[]);
    assert_eq!(counters(&g, listener), 0);
    assert_eq!(g.s.player(g.me).life(), 20);
    assert_eq!(g.s.player(g.them).life(), 18);
}

#[test]
fn a_lifelink_spell_damaging_several_recipients_gains_once() {
    let mut g = game();
    let listener = mine(&mut g, LISTENER.name);
    theirs(&mut g, BEAR.name);
    let pyre = g.give(g.me, PYRE.name, Zone::Hand);
    g.main(g.me);
    g.pick(cast(pyre));
    g.pass_both();
    assert_eq!(g.s.object(pyre).zone(), Zone::Graveyard);
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(
        counters(&g, listener),
        1,
        "one instruction's damage is one event"
    );
    // One damage to the opponent, the Bear and the listener.
    assert_eq!(g.s.player(g.me).life(), 23);
    assert_eq!(g.s.player(g.them).life(), 20 - 1 - 3);
}
