//! Abilities that trigger on the recipient side of damage: "whenever this creature is dealt
//! damage" (once for each recipient of a simultaneous dealing, with the total), "whenever
//! you're dealt damage" (likewise) and "whenever a creature deals damage to you" (once for each
//! source), each shown with test cards.
//!
//! Most listeners gain 10 life for each time they trigger and then "that much" life, so a life
//! total shows both how many times an ability triggered and for how much.

use vellum_card::effect::build::{gain_life, you};
use vellum_card::{DamageTaker, PreventSide, Prevention, Regeneration, Replacement};

use super::LAND;
use super::cast::{Game, cast};
use super::events::resolve_all;
use crate::facade::card::{
    Ability, Amount, CardDef, Effect, Face, Keywords, Objects, Players, Recipients, Subject,
    Trigger, TriggerEvent, Types,
};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Sink;
use crate::facade::replacement::event::{EventKind, Recipient};
use crate::facade::state::Zone;
use crate::facade::{
    CardTable, Choice, DecisionKind, Decklist, Large, Opt, Outcome, Profile, Replay, Scratch,
    StallReason, Step, TurnStep, apply, next,
};
use vellum_kernel::ids::{LargeCardIx, LargeSlot, SlotId as _};
use vellum_kernel::query::Copiable;
use vellum_kernel::zone::Place;

const CREATURE: Filter = Filter::Types(Types::CREATURE);
const PLANESWALKER: Filter = Filter::Types(Types::PLANESWALKER);

/// "You gain 10 life", once for each time the ability triggers, then "you gain that much
/// life".
const COUNTED: &[Effect] = &[
    gain_life(you(), 10),
    Effect::GainLife {
        player: Players::You,
        amount: Amount::Carried,
    },
];

const fn counting(trigger: &'static Trigger) -> Ability {
    Ability::triggered(trigger).effect(&Effect::Sequence(COUNTED))
}

/// A creature card of the test pool, with its abilities.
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

/// "Whenever this creature is dealt damage, you gain 10 life, then you gain that much life."
static REACTOR: CardDef = creature!(
    "Test Reactor",
    3,
    6,
    Keywords::NONE,
    &[counting(&Trigger::IS_DEALT_DAMAGE)],
);
/// "Whenever this creature is dealt combat damage, ..."
static WALL: CardDef = creature!(
    "Test Wall",
    0,
    6,
    Keywords::NONE,
    &[counting(
        &const { Trigger::is_dealt_damage(Subject::This, true) }
    )],
);
/// "Whenever this creature is dealt damage, it deals that much damage to each opponent."
static RECKONER: CardDef = creature!(
    "Test Reckoner",
    1,
    1,
    Keywords::NONE,
    &[
        Ability::triggered(&Trigger::IS_DEALT_DAMAGE).effect(&Effect::DealDamage {
            to: Recipients::Players(Players::EachOpponent),
            amount: Amount::Carried,
        })
    ],
);
/// Dread's ability: "Whenever a creature deals damage to you, destroy it."
static DREAD: CardDef = vellum_card::definition::card(
    "Test Dread",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(
            &const { Trigger::deals_damage_to(Subject::A(CREATURE), Players::You, false) },
        )
        .effect(&Effect::Destroy {
            objects: Objects::TriggeredOn,
            regeneration: Regeneration::Allowed,
        })])],
);
/// "Whenever you're dealt damage, ..."
static LICH: CardDef = vellum_card::definition::card(
    "Test Lich",
    &[Face::EMPTY.types(Types::ENCHANTMENT).abilities(&[counting(
        &const { Trigger::player_dealt_damage(Players::You, false) },
    )])],
);
/// "Whenever you're dealt damage, you gain 10 life."
static TENFOLD_LICH: CardDef = vellum_card::definition::card(
    "Test Tenfold Lich",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(
            &const { Trigger::player_dealt_damage(Players::You, false) },
        )
        .effect(&gain_life(you(), 10))])],
);
/// "Whenever a planeswalker is dealt damage, ..."
static WATCHER: CardDef = vellum_card::definition::card(
    "Test Watcher",
    &[Face::EMPTY.types(Types::ENCHANTMENT).abilities(&[counting(
        &const { Trigger::is_dealt_damage(Subject::A(PLANESWALKER), false) },
    )])],
);
/// "Prevent all damage that would be dealt to you."
static CHASM: CardDef = vellum_card::definition::card(
    "Test Chasm",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::replacing(&Replacement::prevents_damage_to(
            Players::You,
        ))])],
);
/// "Prevent the next 2 damage that would be dealt to you this turn."
static SHIELD: CardDef = vellum_card::definition::card(
    "Test Shield",
    &[Face {
        has_mana_cost: true,
        types: Types::INSTANT,
        abilities: &[Ability::spell().effect(&Effect::PreventDamage {
            to: Recipients::Players(Players::You),
            prevention: Prevention::Next(2),
            from: None,
            side: PreventSide::To,
            combat_only: false,
        })],
        ..Face::EMPTY
    }],
);
static WALKER: CardDef = vellum_card::definition::card(
    "Test Walker",
    &[Face::EMPTY.types(Types::PLANESWALKER).loyalty(4)],
);
static BEAR: CardDef = creature!("Test Bear", 2, 2, Keywords::NONE, &[]);
static KNIGHT: CardDef = creature!("Test Knight", 2, 2, Keywords::FIRST_STRIKE, &[]);
static GIANT: CardDef = creature!("Test Giant", 127, 127, Keywords::NONE, &[]);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &REACTOR,
    &WALL,
    &RECKONER,
    &DREAD,
    &LICH,
    &WATCHER,
    &CHASM,
    &SHIELD,
    &WALKER,
    &BEAR,
    &KNIGHT,
    &GIANT,
    &TENFOLD_LICH,
]);

const DECK: &Decklist = &[
    (20, LAND.name),
    (1, REACTOR.name),
    (1, WALL.name),
    (1, RECKONER.name),
    (1, DREAD.name),
    (1, LICH.name),
    (1, WATCHER.name),
    (1, CHASM.name),
    (1, SHIELD.name),
    (1, WALKER.name),
    (4, BEAR.name),
    (2, KNIGHT.name),
    (3, GIANT.name),
    (1, TENFOLD_LICH.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Puts a card of the starting player's onto the battlefield.
fn mine(g: &mut Game, name: &str) -> Slot {
    g.give(g.me, name, Zone::Battlefield)
}

/// Puts a card of the other player's onto the battlefield.
fn theirs(g: &mut Game, name: &str) -> Slot {
    g.give(g.them, name, Zone::Battlefield)
}

/// Plays this turn's combat: the active player attacks with `attackers`, each pair of
/// `blocks` is a blocker and the attacker it blocks, and every other question takes its first
/// answer, until the postcombat main phase with every trigger resolved. Copies of a card are
/// alike, and a decision offers one of them, so each is picked by its name.
fn fight(g: &mut Game, attackers: &[Slot], blocks: &[(Slot, Slot)]) {
    let mut attacking = attackers.iter();
    let mut blocking = blocks.iter();
    let mut block_target = None;
    loop {
        // A game that stops (`a_combat_total_past_the_small_count_needs_the_large_layout`)
        // ends the fight.
        let d = match next(&mut g.s, &g.t, &mut g.x, &mut Replay) {
            Step::Decide(d) => d,
            Step::Over(_) => return,
        };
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
            _ => g.choose(Choice(0)),
        }
    }
}

/// Who is dealt damage in [`deal`].
#[derive(Clone, Copy)]
enum To {
    /// The starting player.
    Me,
    /// The other player.
    Them,
    /// The permanent in this slot.
    Permanent(Slot),
}

/// Deals `amount` damage from `source` to `to` outside combat, as an effect does, and returns
/// how much was dealt.
fn deal(g: &mut Game, source: Slot, to: To, amount: u8) -> u8 {
    let to = match to {
        To::Me => Recipient::Player(g.me),
        To::Them => Recipient::Player(g.them),
        To::Permanent(slot) => Recipient::Permanent(g.s.object_ref(slot)),
    };
    let source = g.s.object_ref(source);
    // The test put the permanents onto the battlefield directly.
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    crate::facade::combat::damage::deal(&mut game, source, to, amount, false).unwrap()
}

#[test]
fn a_creature_blocked_by_two_creatures_triggers_once_for_the_total() {
    let mut g = game();
    let reactor = mine(&mut g, REACTOR.name);
    let first = theirs(&mut g, BEAR.name);
    let second = theirs(&mut g, BEAR.name);
    fight(&mut g, &[reactor], &[(first, reactor), (second, reactor)]);
    assert_eq!(g.s.player(g.me).life(), 20 + 10 + 4);
}

/// Three unblocked attackers deal a player 381 damage at once, more than the small layout's
/// count holds: the game stops for want of capacity, so it is replayed in the large layout,
/// rather than "you're dealt damage" triggering for a total cut down to 255.
#[test]
fn a_combat_total_past_the_small_count_needs_the_large_layout() {
    let mut g = game();
    theirs(&mut g, LICH.name);
    let giants = [0; 3].map(|_| mine(&mut g, GIANT.name));
    fight(&mut g, &giants, &[]);
    assert_eq!(
        g.s.outcome(),
        Some(Outcome::Stalled(StallReason::Capacity)),
        "their life {}",
        g.s.player(g.them).life()
    );
}

#[test]
fn first_strike_and_regular_damage_trigger_once_each() {
    let mut g = game();
    let reactor = mine(&mut g, REACTOR.name);
    let knight = theirs(&mut g, KNIGHT.name);
    let bear = theirs(&mut g, BEAR.name);
    fight(&mut g, &[reactor], &[(knight, reactor), (bear, reactor)]);
    assert_eq!(g.s.player(g.me).life(), 20 + (10 + 2) + (10 + 2));
}

#[test]
fn fully_prevented_damage_triggers_nothing_and_partly_prevented_damage_triggers_for_the_rest() {
    let mut g = game();
    theirs(&mut g, LICH.name);
    theirs(&mut g, DREAD.name);
    let chasm = theirs(&mut g, CHASM.name);
    let bear = mine(&mut g, BEAR.name);
    assert_eq!(deal(&mut g, bear, To::Them, 2), 0);
    assert!(g.s.triggers().is_empty(), "no damage was dealt");

    crate::facade::replacement::event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        chasm,
        Zone::Graveyard,
        crate::facade::replacement::event::Reason::Destroy,
    )
    .unwrap();
    let shield = g.give(g.them, SHIELD.name, Zone::Hand);
    g.main(g.them);
    g.pick(cast(shield));
    g.pass_both();
    assert_eq!(g.s.object(shield).zone(), Zone::Graveyard);
    assert_eq!(deal(&mut g, bear, To::Them, 3), 1);
    assert_eq!(
        g.s.triggers().len(),
        2,
        "you're dealt damage, and a creature dealt it"
    );
    assert!(g.s.triggers().iter().all(|tr| tr.info.amount == 1));
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(g.s.player(g.them).life(), 20 - 1 + 10 + 1);
    assert_eq!(g.s.object(bear).zone(), Zone::Graveyard);
}

#[test]
fn a_creature_dealt_lethal_damage_still_triggers_and_deals_the_damage() {
    let mut g = game();
    let reckoner = mine(&mut g, RECKONER.name);
    let bear = theirs(&mut g, BEAR.name);
    deal(&mut g, bear, To::Permanent(reckoner), 2);
    assert_eq!(g.s.triggers().len(), 1);
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(g.s.object(reckoner).zone(), Zone::Graveyard);
    assert_eq!(
        g.s.player(g.them).life(),
        18,
        "its last known information deals it"
    );
}

#[test]
fn damage_to_a_planeswalker_matches_a_planeswalker_subject() {
    let mut g = game();
    mine(&mut g, WATCHER.name);
    let walker = theirs(&mut g, WALKER.name);
    let bear = mine(&mut g, BEAR.name);
    deal(&mut g, bear, To::Permanent(walker), 2);
    deal(&mut g, bear, To::Permanent(bear), 1);
    assert_eq!(g.s.triggers().len(), 1, "the bear is no planeswalker");
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(g.s.player(g.me).life(), 20 + 10 + 2);
}

#[test]
fn combat_damage_only_ignores_damage_outside_combat() {
    let mut g = game();
    let wall = theirs(&mut g, WALL.name);
    let bear = mine(&mut g, BEAR.name);
    deal(&mut g, bear, To::Permanent(wall), 2);
    assert!(g.s.triggers().is_empty());
    fight(&mut g, &[bear], &[(wall, bear)]);
    assert_eq!(g.s.player(g.them).life(), 20 + 10 + 2);
}

#[test]
fn a_creature_dealing_damage_to_you_triggers_once_for_each_attacker() {
    let mut g = game();
    theirs(&mut g, DREAD.name);
    let first = mine(&mut g, BEAR.name);
    // A creature that deals no damage to the player is not destroyed.
    let second = mine(&mut g, KNIGHT.name);
    let third = mine(&mut g, BEAR.name);
    fight(&mut g, &[first, third], &[]);
    assert_eq!(g.s.player(g.them).life(), 16);
    assert_eq!(g.s.object(first).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(third).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(second).zone(), Zone::Battlefield);
}

#[test]
fn each_trigger_for_a_source_names_that_source() {
    let mut g = game();
    theirs(&mut g, DREAD.name);
    let first = mine(&mut g, BEAR.name);
    let second = mine(&mut g, BEAR.name);
    deal(&mut g, first, To::Them, 2);
    deal(&mut g, second, To::Them, 2);
    let named: Vec<_> = g.s.triggers().iter().map(|tr| tr.info.object).collect();
    assert_eq!(
        named,
        vec![Some(g.s.object_ref(first)), Some(g.s.object_ref(second))]
    );
}

#[test]
fn a_noncreature_source_does_not_match_a_creature_subject() {
    let mut g = game();
    theirs(&mut g, DREAD.name);
    let land = mine(&mut g, LAND.name);
    deal(&mut g, land, To::Them, 2);
    assert!(g.s.triggers().is_empty());
}

#[test]
fn you_are_dealt_damage_by_two_attackers_once_for_the_total() {
    let mut g = game();
    theirs(&mut g, LICH.name);
    let first = mine(&mut g, BEAR.name);
    let second = mine(&mut g, BEAR.name);
    fight(&mut g, &[first, second], &[]);
    assert_eq!(g.s.player(g.them).life(), 20 - 4 + 10 + 4);
}

#[test]
fn damage_to_the_opponent_does_not_match_you() {
    let mut g = game();
    theirs(&mut g, LICH.name);
    theirs(&mut g, DREAD.name);
    let bear = theirs(&mut g, BEAR.name);
    deal(&mut g, bear, To::Me, 2);
    assert!(g.s.triggers().is_empty());
}

#[test]
fn damage_dealt_twice_in_sequence_triggers_twice() {
    let mut g = game();
    let reactor = mine(&mut g, REACTOR.name);
    let bear = theirs(&mut g, BEAR.name);
    deal(&mut g, bear, To::Permanent(reactor), 1);
    deal(&mut g, bear, To::Permanent(reactor), 2);
    let amounts: Vec<_> = g.s.triggers().iter().map(|tr| tr.info.amount).collect();
    assert_eq!(amounts, vec![1, 2]);
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(g.s.player(g.me).life(), 20 + 11 + 12);
}

#[test]
fn the_three_forms_classify_as_dealt_damage() {
    for to in [
        DamageTaker::Permanent,
        DamageTaker::Player,
        DamageTaker::PlayerBySource,
    ] {
        let event = TriggerEvent::IsDealtDamage { to, combat: false };
        assert_eq!(
            vellum_kernel::listener::ClassifiedTrigger::classify(event)
                .unwrap()
                .kind(),
            EventKind::DealtDamage
        );
    }
}

#[test]
fn decks_without_the_trigger_do_not_listen_for_it() {
    let deck: &Decklist = &[(30, LAND.name), (10, BEAR.name), (2, KNIGHT.name)];
    let g = Game::with(&CARDS, deck, Profile::EXACT);
    assert!(!g.t.listens_anywhere().hears(EventKind::DealtDamage));
}

/// In the large layout, five alike tokens are one token stack. Damage the stack deals a player
/// at once is still one dealing to that player, so "whenever you're dealt damage" triggers once.
#[test]
fn a_token_stack_dealing_you_damage_triggers_you_are_dealt_damage_once() {
    let mut g = game();
    let them = g.them;
    theirs(&mut g, TENFOLD_LICH.name);
    let mut large = g.s.widen();
    let card = g.t.index_of::<LargeCardIx>(&BEAR).unwrap();
    let slot = LargeSlot::pool()
        .find(|&slot| large.object(slot).zone() == Zone::Nowhere)
        .expect("a free slot");
    large
        .make_token_stack(&g.t, slot, g.me, Copiable::of_card(card), 5)
        .unwrap();
    large
        .move_object(&mut Sink::off(), slot, Zone::Battlefield, Place::Top)
        .unwrap();
    let mut x = Scratch::<Large>::new();
    crate::facade::continuous::layers::refresh(&mut large, &g.t, &mut x.events).unwrap();
    let source = large.object_ref(slot);
    let mut game = crate::facade::game::Game::new(&mut large, &g.t, &mut x.events);
    let dealt =
        crate::facade::combat::damage::deal(&mut game, source, Recipient::Player(them), 2, false)
            .unwrap();
    loop {
        match next(&mut large, &g.t, &mut x, &mut Replay) {
            Step::Decide(d) if d.kind == DecisionKind::Priority && large.stack().is_empty() => {
                break;
            }
            Step::Decide(_) => apply(&mut large, &g.t, &mut x, &mut Replay, Choice(0)),
            Step::Over(o) => panic!("the game ended: {o:?}"),
        }
    }
    let life = vellum_kernel::Number::to_i64(large.player(them).life());
    assert_eq!(life, 20 - dealt.cast_signed() + 10, "one trigger");
}
