//! Abilities that trigger when a permanent becomes tapped or untapped
//! ([`TriggerEvent::BecomesTapped`], [`TriggerEvent::BecomesUntapped`]), each shown with test
//! cards: by attacking, by a {T} mana ability, by an effect and in the untap step, and never by
//! entering the battlefield tapped or untapped (CR 603.2e) or by a stun counter removed instead
//! of untapping (CR 603.2g).
//!
//! Every listener gains its controller 10 life each time it triggers, so a life total shows how
//! many times the abilities triggered.

use vellum_card::CounterKind;
use vellum_card::effect::build::{add_counters, create_tapped_tokens, gain_life, target, you};
use vellum_card::target::{TargetKind, TargetSpec};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::card::{
    Ability, CardDef, Effect, Face, Keywords, ManaCost, Players, Subject, Trigger, TriggerEvent,
    Types,
};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::EventKind;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile, TurnStep};

const CREATURE: Filter = Filter::Types(Types::CREATURE);
const GAIN: Effect = gain_life(you(), 10);

/// A creature card of the test pool, with its abilities.
macro_rules! creature {
    ($name:expr, $keywords:expr, $abilities:expr $(,)?) => {
        vellum_card::definition::card(
            $name,
            &[Face {
                types: Types::CREATURE,
                power: Some(2),
                toughness: Some(2),
                keywords: $keywords,
                abilities: $abilities,
                ..Face::EMPTY
            }],
        )
    };
}

/// An enchantment of the test pool with one ability that gains 10 life on `trigger`.
macro_rules! listener {
    ($name:expr, $trigger:expr $(,)?) => {
        vellum_card::definition::card(
            $name,
            &[Face::EMPTY
                .types(Types::ENCHANTMENT)
                .abilities(&[Ability::triggered($trigger).effect(&GAIN)])],
        )
    };
}

/// "Whenever this creature becomes tapped, you gain 10 life."
static SAGE: CardDef = creature!(
    "Test Tapsage",
    Keywords::NONE,
    &[Ability::triggered(&Trigger::BECOMES_TAPPED).effect(&GAIN)],
);
/// The same, with vigilance.
static WARDEN: CardDef = creature!(
    "Test Warden",
    Keywords::VIGILANCE,
    &[Ability::triggered(&Trigger::BECOMES_TAPPED).effect(&GAIN)],
);
/// "Inspired — Whenever this creature becomes untapped, you gain 10 life."
static SEER: CardDef = creature!(
    "Test Seer",
    Keywords::NONE,
    &[Ability::triggered(&Trigger::BECOMES_UNTAPPED)
        .effect(&GAIN)
        .inspired()],
);
/// "Whenever a land you control becomes tapped, you gain 10 life."
static LAND_WATCH: CardDef = listener!(
    "Test Land Watch",
    &const {
        Trigger::becomes_tapped(Subject::A(Filter::All(&[
            Filter::Types(Types::LAND),
            Filter::Whose(&Players::You),
        ])))
    },
);
/// "Whenever a creature with a +1/+1 counter on it becomes tapped, you gain 10 life."
static MARKED_WATCH: CardDef = listener!(
    "Test Marked Watch",
    &const {
        Trigger::becomes_tapped(Subject::A(Filter::All(&[
            CREATURE,
            Filter::WithCounter(CounterKind::PlusOne),
        ])))
    },
);
/// "Whenever a creature becomes tapped, you gain 10 life."
static TAP_WATCH: CardDef = listener!(
    "Test Tap Watch",
    &const { Trigger::becomes_tapped(Subject::A(CREATURE)) },
);
/// "Whenever a creature becomes untapped, you gain 10 life."
static UNTAP_WATCH: CardDef = listener!(
    "Test Untap Watch",
    &const { Trigger::becomes_untapped(Subject::A(CREATURE)) },
);
static BEAR_TOKEN: CardDef = vellum_card::definition::card(
    "Bear Token",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        ..Face::EMPTY
    }],
);
/// "Create two tapped 2/2 Bear creature tokens."
static SPROUT: CardDef = CardDef {
    tokens: &[&BEAR_TOKEN],
    ..vellum_card::definition::card(
        "Test Sprout",
        &[Face {
            types: Types::SORCERY,
            has_mana_cost: true,
            abilities: &[Ability::spell().effect(&create_tapped_tokens(you(), &BEAR_TOKEN, 2))],
            ..Face::EMPTY
        }],
    )
};
/// A sorcery costing {W} that does nothing else.
static PING: CardDef = vellum_card::definition::card(
    "Test Ping",
    &[Face {
        types: Types::SORCERY,
        cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
        has_mana_cost: true,
        abilities: &[Ability::spell().effect(&Effect::Sequence(&[]))],
        ..Face::EMPTY
    }],
);
/// "Put a stun counter on target creature", so the game has stun counters.
static STUNNER: CardDef = vellum_card::definition::card(
    "Test Stunner",
    &[Face {
        types: Types::INSTANT,
        has_mana_cost: true,
        abilities: &[Ability::spell()
            .target(&TargetSpec::one(TargetKind::Permanent, CREATURE))
            .effect(&add_counters(target(), CounterKind::Stun, 1))],
        ..Face::EMPTY
    }],
);
static BEAR: CardDef = creature!("Test Plain Bear", Keywords::NONE, &[]);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &SAGE,
    &WARDEN,
    &SEER,
    &LAND_WATCH,
    &MARKED_WATCH,
    &TAP_WATCH,
    &UNTAP_WATCH,
    &BEAR_TOKEN,
    &SPROUT,
    &PING,
    &STUNNER,
    &BEAR,
]);

const DECK: &Decklist = &[
    (20, LAND.name),
    (2, SAGE.name),
    (1, WARDEN.name),
    (2, SEER.name),
    (1, LAND_WATCH.name),
    (1, MARKED_WATCH.name),
    (1, TAP_WATCH.name),
    (1, UNTAP_WATCH.name),
    (1, SPROUT.name),
    (1, PING.name),
    (1, STUNNER.name),
    (4, BEAR.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Puts a card of the starting player's onto the battlefield.
fn mine(g: &mut Game, name: &str) -> Slot {
    g.give(g.me, name, Zone::Battlefield)
}

fn life(g: &Game) -> i32 {
    g.s.player(g.me).life().into()
}

/// The decision with every waiting trigger on the stack and the stack resolved.
fn resolve(g: &mut Game) {
    loop {
        g.decide();
        if g.s.stack().is_empty() && g.s.triggers().is_empty() {
            return;
        }
        g.choose(Choice(0));
    }
}

/// Runs `body` inside a game handle of `g`, after refreshing the layers the test changed.
fn with(
    g: &mut Game,
    body: impl FnOnce(&mut crate::facade::game::Game<'_, vellum_kernel::layout::Small>),
) {
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    body(&mut game);
}

fn tap(g: &mut Game, slot: Slot) {
    with(g, |game| {
        let permanent = game.state.permanent_at(slot).unwrap();
        crate::facade::actions::tap::tap(game, permanent).unwrap();
    });
}

fn untap(g: &mut Game, slot: Slot) {
    with(g, |game| {
        let permanent = game.state.permanent_at(slot).unwrap();
        crate::facade::actions::tap::untap(game, permanent).unwrap();
    });
}

/// The starting player attacks with `attackers` this turn, the other player does not block,
/// and every other question takes its first answer, until the postcombat main phase with
/// every trigger resolved.
fn attack(g: &mut Game, attackers: &[Slot]) {
    g.at(g.me, TurnStep::BeginningOfCombat);
    let mut attacking = attackers.iter();
    loop {
        let d = g.decide();
        if g.s.turn().step() == TurnStep::PostcombatMain
            && g.s.stack().is_empty()
            && g.s.triggers().is_empty()
        {
            return;
        }
        match d.kind {
            DecisionKind::Attacker => match attacking.next() {
                Some(&slot) => {
                    let c = (0..d.len() as u16)
                        .map(Choice)
                        .find(|&c| {
                            matches!(d.candidates.option(c), Some(Opt::Attack { slot: s, .. }) if s == slot)
                        })
                        .expect("the attacker is offered");
                    g.choose(c);
                }
                None => g.pick(Opt::Done),
            },
            _ => g.choose(Choice(0)),
        }
    }
}

#[test]
fn attacking_taps_and_triggers_but_attacking_with_vigilance_does_not() {
    let mut g = game();
    let sage = mine(&mut g, SAGE.name);
    let warden = mine(&mut g, WARDEN.name);
    attack(&mut g, &[sage, warden]);
    assert!(g.s.object(sage).is_tapped());
    assert!(!g.s.object(warden).is_tapped());
    assert_eq!(life(&g), 20 + 10);
}

#[test]
fn an_effect_taps_and_triggers_but_tapping_a_tapped_permanent_does_not() {
    let mut g = game();
    let sage = mine(&mut g, SAGE.name);
    tap(&mut g, sage);
    assert_eq!(g.s.triggers().len(), 1);
    tap(&mut g, sage);
    assert_eq!(g.s.triggers().len(), 1, "it was already tapped");
    resolve(&mut g);
    assert_eq!(life(&g), 30);
}

#[test]
fn a_mana_ability_taps_and_its_trigger_waits_until_the_spell_is_cast() {
    let mut g = game();
    mine(&mut g, LAND_WATCH.name);
    let land = mine(&mut g, LAND.name);
    let ping = g.give(g.me, PING.name, Zone::Hand);
    g.pick(cast(ping));
    assert!(g.s.object(land).is_tapped());
    assert_eq!(g.s.object(ping).zone(), Zone::Stack);
    assert_eq!(life(&g), 20, "the trigger has not resolved");
    assert_eq!(
        g.s.stack().len() + g.s.triggers().len(),
        2,
        "the spell, and the trigger waiting to go on the stack above it"
    );
    resolve(&mut g);
    assert_eq!(life(&g), 30);
}

#[test]
fn a_land_the_opponent_controls_does_not_match_a_land_you_control() {
    let mut g = game();
    mine(&mut g, LAND_WATCH.name);
    let theirs = g.give(g.them, LAND.name, Zone::Battlefield);
    tap(&mut g, theirs);
    assert!(g.s.triggers().is_empty());
}

#[test]
fn a_creature_that_stopped_matching_before_it_became_tapped_does_not_trigger() {
    let mut g = game();
    mine(&mut g, MARKED_WATCH.name);
    let marked = mine(&mut g, BEAR.name);
    let plain = mine(&mut g, BEAR.name);
    g.s.board()
        .set_counters(marked, CounterKind::PlusOne, 1)
        .unwrap();
    g.s.board()
        .set_counters(plain, CounterKind::PlusOne, 1)
        .unwrap();
    g.s.board()
        .set_counters(plain, CounterKind::PlusOne, 0)
        .unwrap();
    tap(&mut g, plain);
    assert!(g.s.triggers().is_empty());
    tap(&mut g, marked);
    assert_eq!(g.s.triggers().len(), 1);
}

#[test]
fn tokens_created_tapped_and_permanents_entering_untapped_trigger_nothing() {
    let mut g = game();
    mine(&mut g, TAP_WATCH.name);
    mine(&mut g, UNTAP_WATCH.name);
    let sprout = g.give(g.me, SPROUT.name, Zone::Hand);
    g.pick(cast(sprout));
    g.pass_both();
    let tokens: Vec<Slot> =
        g.s.battlefield()
            .iter()
            .copied()
            .filter(|&slot| g.s.definition_name(&g.t, slot) == BEAR_TOKEN.name)
            .collect();
    assert_eq!(tokens.len(), 2);
    assert!(tokens.iter().all(|&slot| g.s.object(slot).is_tapped()));
    resolve(&mut g);
    assert_eq!(life(&g), 20, "nothing became tapped or untapped");
    // Entering untapped is no untapping either.
    let bear = g.give(g.me, BEAR.name, Zone::Hand);
    crate::facade::replacement::event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        bear,
        Zone::Battlefield,
        crate::facade::replacement::event::Reason::Effect,
    )
    .unwrap();
    assert!(g.s.triggers().is_empty());
}

#[test]
fn an_effect_untaps_and_triggers() {
    let mut g = game();
    let seer = mine(&mut g, SEER.name);
    tap(&mut g, seer);
    assert!(g.s.triggers().is_empty(), "it listens to untapping only");
    untap(&mut g, seer);
    assert_eq!(g.s.triggers().len(), 1);
    untap(&mut g, seer);
    assert_eq!(g.s.triggers().len(), 1, "it was already untapped");
}

#[test]
fn the_untap_step_triggers_and_the_trigger_goes_on_the_stack_in_the_upkeep() {
    let mut g = game();
    let seer = mine(&mut g, SEER.name);
    let stunned = mine(&mut g, SEER.name);
    tap(&mut g, seer);
    tap(&mut g, stunned);
    g.s.board()
        .set_counters(stunned, CounterKind::Stun, 1)
        .unwrap();
    // Under full control the starting player gets priority in their upkeep.
    g.s.set_profile(Profile {
        full_control: Some(g.me),
        ..g.s.profile()
    });
    g.at(g.them, TurnStep::End);
    loop {
        g.decide();
        if !g.s.stack().is_empty() {
            break;
        }
        g.choose(Choice(0));
    }
    assert_eq!(g.s.turn().active(), g.me);
    assert_eq!(g.s.turn().step(), TurnStep::Upkeep);
    assert_eq!(
        g.s.stack().len(),
        1,
        "the stunned creature lost its stun counter instead of untapping"
    );
    assert!(!g.s.object(seer).is_tapped());
    assert!(g.s.object(stunned).is_tapped());
    assert_eq!(g.s.counters_of(stunned, CounterKind::Stun), 0);
    resolve(&mut g);
    assert_eq!(life(&g), 30);
}

#[test]
fn the_events_classify_as_tapped_and_untapped_and_decks_without_them_do_not_listen() {
    let kind = |event| {
        vellum_kernel::listener::ClassifiedTrigger::classify(event)
            .unwrap()
            .kind()
    };
    assert_eq!(kind(TriggerEvent::BecomesTapped), EventKind::Tapped);
    assert_eq!(kind(TriggerEvent::BecomesUntapped), EventKind::Untapped);
    let deck: &Decklist = &[(30, LAND.name), (10, BEAR.name)];
    let g = Game::with(&CARDS, deck, Profile::EXACT);
    assert!(!g.t.listens_anywhere().hears(EventKind::Tapped));
    assert!(!g.t.listens_anywhere().hears(EventKind::Untapped));
}
