//! "Whenever this creature deals damage to a player" and "to an opponent", as Hypnotic
//! Specter says (CR 603.2, CR 120.1): combat damage and damage outside combat both trigger,
//! once for each event of damage, with the player dealt the damage as "that player" and the
//! damage dealt as the amount. Damage to a planeswalker, damage that was prevented and, for
//! "an opponent", damage to the creature's controller trigger nothing.
//!
//! Each listener gains 10 life for each time it triggers and then "that much" life, so a life
//! total shows both how many times it triggered and for how much.

use vellum_card::effect::build::{gain_life, you};
use vellum_card::{Replacement, TriggerEvent};

use super::LAND;
use super::cast::Game;
use super::events::resolve_all;
use crate::facade::card::{
    Ability, Amount, CardDef, Effect, Face, Keywords, Players, Trigger, Types,
};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{EventKind, Recipient};
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile, TurnStep};

/// "You gain 10 life", once for each time the ability triggers, then "you gain that much
/// life".
const COUNTED: &[Effect] = &[
    gain_life(you(), 10),
    Effect::GainLife {
        player: Players::You,
        amount: Amount::Carried,
    },
];

/// A creature card of the test pool, with its keywords and abilities.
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

/// "Whenever this creature deals damage to a player, you gain 10 life, then you gain that
/// much life."
static SPECTER: CardDef = creature!(
    "Test Specter",
    Keywords::NONE,
    &[Ability::triggered(&Trigger::DEALS_DAMAGE_TO_A_PLAYER).effect(&Effect::Sequence(COUNTED))],
);
/// "Whenever this creature deals damage to an opponent, ..."
static RAIDER: CardDef =
    creature!(
        "Test Raider",
        Keywords::NONE,
        &[Ability::triggered(&Trigger::DEALS_DAMAGE_TO_AN_OPPONENT)
            .effect(&Effect::Sequence(COUNTED))],
    );
/// [`SPECTER`] with double strike.
static DUELIST: CardDef = creature!(
    "Test Duelist",
    Keywords::DOUBLE_STRIKE,
    &[Ability::triggered(&Trigger::DEALS_DAMAGE_TO_A_PLAYER).effect(&Effect::Sequence(COUNTED))],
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
static WALKER: CardDef = vellum_card::definition::card(
    "Test Walker",
    &[Face::EMPTY.types(Types::PLANESWALKER).loyalty(4)],
);
static BEAR: CardDef = creature!("Test Bear", Keywords::NONE, &[]);

static CARDS: CardTable =
    CardTable::new(&[&LAND, &SPECTER, &RAIDER, &DUELIST, &CHASM, &WALKER, &BEAR]);

const DECK: &Decklist = &[
    (20, LAND.name),
    (1, SPECTER.name),
    (1, RAIDER.name),
    (1, DUELIST.name),
    (1, CHASM.name),
    (1, WALKER.name),
    (4, BEAR.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Plays this turn's combat: the active player attacks the other player with `attackers`,
/// nobody blocks, and every other question takes its first answer, until the postcombat main
/// phase with every trigger resolved.
fn attack(g: &mut Game, attackers: &[Slot]) {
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
                Some(&wanted) => {
                    let c = (0..d.len() as u16)
                        .map(Choice)
                        .find(|&c| {
                            matches!(d.candidates.option(c),
                                Some(Opt::Attack { slot, .. }) if slot == wanted)
                        })
                        .expect("the attacker offered");
                    g.choose(c);
                }
                None => g.pick(Opt::Done),
            },
            DecisionKind::Blocker => g.pick(Opt::Done),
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
fn combat_damage_and_damage_outside_combat_both_trigger() {
    let mut g = game();
    let specter = g.give(g.me, SPECTER.name, Zone::Battlefield);
    deal(&mut g, specter, To::Them, 1);
    assert_eq!(g.s.triggers().len(), 1);
    let trigger = g.s.triggers()[0].info;
    assert_eq!(
        trigger.player(),
        g.them,
        "that player is the one dealt damage"
    );
    assert_eq!(trigger.amount, 1);
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(g.s.player(g.me).life(), 20 + 10 + 1);
    attack(&mut g, &[specter]);
    assert_eq!(g.s.player(g.them).life(), 20 - 1 - 2);
    assert_eq!(g.s.player(g.me).life(), 20 + 11 + 12);
}

#[test]
fn damage_to_a_planeswalker_or_a_creature_does_not_trigger() {
    let mut g = game();
    let specter = g.give(g.me, SPECTER.name, Zone::Battlefield);
    let walker = g.give(g.them, WALKER.name, Zone::Battlefield);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    deal(&mut g, specter, To::Permanent(walker), 2);
    deal(&mut g, specter, To::Permanent(bear), 1);
    assert!(g.s.triggers().is_empty());
}

#[test]
fn prevented_damage_does_not_trigger() {
    let mut g = game();
    let specter = g.give(g.me, SPECTER.name, Zone::Battlefield);
    g.give(g.them, CHASM.name, Zone::Battlefield);
    assert_eq!(deal(&mut g, specter, To::Them, 2), 0);
    assert!(g.s.triggers().is_empty());
}

#[test]
fn to_an_opponent_ignores_damage_to_its_controller() {
    let mut g = game();
    let raider = g.give(g.me, RAIDER.name, Zone::Battlefield);
    deal(&mut g, raider, To::Me, 2);
    assert!(g.s.triggers().is_empty());
    deal(&mut g, raider, To::Them, 2);
    assert_eq!(g.s.triggers().len(), 1);
    // "To a player" sees its controller too.
    let specter = g.give(g.me, SPECTER.name, Zone::Battlefield);
    deal(&mut g, specter, To::Me, 2);
    assert_eq!(g.s.triggers().len(), 2);
}

#[test]
fn double_strike_triggers_once_in_each_combat_damage_step() {
    let mut g = game();
    let duelist = g.give(g.me, DUELIST.name, Zone::Battlefield);
    attack(&mut g, &[duelist]);
    assert_eq!(g.s.player(g.them).life(), 20 - 4);
    assert_eq!(g.s.player(g.me).life(), 20 + 12 + 12);
}

#[test]
fn another_creatures_damage_does_not_trigger_it() {
    let mut g = game();
    g.give(g.me, SPECTER.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    deal(&mut g, bear, To::Them, 2);
    assert!(g.s.triggers().is_empty());
}

#[test]
fn it_classifies_as_damage_and_names_a_player() {
    let event = TriggerEvent::DealsDamageToPlayer;
    assert_eq!(
        vellum_kernel::listener::ClassifiedTrigger::classify(event)
            .unwrap()
            .kind(),
        EventKind::Damage
    );
    assert!(event.names_a_player());
}
