//! The monarch and the initiative (CR 726 and CR 727): designations one player at a time
//! holds, whose triggered abilities have no source and are controlled by their holder.
//! Test-only sorceries say "You become the monarch" and "You take the initiative", an
//! enchantment says "Whenever you become the monarch, you gain 1 life", and a creature says
//! "When this creature enters, exile target creature an opponent controls until an opponent
//! becomes the monarch", as Palace Jailer does. A free instant says "Destroy target creature.".

use vellum_card::designations::{THE_INITIATIVE, THE_MONARCH};
use vellum_card::effect::build::delay_with;
use vellum_card::effect::build::{
    become_monarch, carried_object, destroy, exile, gain_life, return_to_battlefield, sequence,
    take_initiative, target, those, you,
};
use vellum_card::{PlayerDesignation, Players};

use super::LAND;
use super::cast::{BEAR, Game, cast};
use crate::facade::card::{Ability, CardDef, Face, TargetSpec, Trigger, Types};
use crate::facade::decision::Opt;
use crate::facade::filter::Filter;
use crate::facade::ids::{Seat, Slot};
use crate::facade::profile::Breakpoint;
use crate::facade::state::{State, TurnStep, Zone, ZoneKey};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Profile};

/// "You become the monarch", for no mana.
static CROWN: CardDef = vellum_card::definition::card(
    "Test Crown",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&become_monarch(you()))])],
)
.creating(&[&THE_MONARCH]);

/// "You take the initiative", for no mana.
static VENTURE: CardDef = vellum_card::definition::card(
    "Test Venture",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&take_initiative(you()))])],
)
.creating(&[&THE_INITIATIVE]);

/// "Whenever an opponent takes the initiative, you gain 1 life."
static RIVAL: CardDef = vellum_card::definition::card(
    "Test Rival",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(&Trigger::takes(
            PlayerDesignation::Initiative,
            Players::EachOpponent,
        ))
        .effect(&gain_life(you(), 1))])],
);

/// "Whenever you become the monarch, you gain 1 life."
static HERALD: CardDef = vellum_card::definition::card(
    "Test Herald",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(&Trigger::takes(
            PlayerDesignation::Monarch,
            Players::You,
        ))
        .effect(&gain_life(you(), 1))])],
);

/// A 1/1 creature for no mana: "When this creature enters, exile target creature an
/// opponent controls until an opponent becomes the monarch." The exile ends as the event
/// happens, so the delayed ability that returns the card waits for an opponent to take the
/// designation, not for one to hold it.
static JAILER: CardDef = vellum_card::definition::card(
    "Test Jailer",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)
        .abilities(&[
            Ability::triggered(&Trigger::ENTERS)
                .target(&TargetSpec::permanent(Filter::All(&[
                    Filter::Types(Types::CREATURE),
                    Filter::Whose(&Players::EachOpponent),
                ])))
                .effect(&sequence(&[exile(target()), delay_with(1, those())])),
            Ability::triggered(
                &Trigger::takes(PlayerDesignation::Monarch, Players::EachOpponent).next(),
            )
            .effect(&return_to_battlefield(carried_object())),
        ])],
);

/// "Destroy target creature", for no mana.
static SNUFF: CardDef = vellum_card::definition::card(
    "Test Snuff",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::permanent(Filter::Types(Types::CREATURE)))
            .effect(&destroy(target()))])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND, &BEAR, &CROWN, &VENTURE, &HERALD, &RIVAL, &JAILER, &SNUFF,
]);
const DECK: &Decklist = &[
    (30, LAND.name),
    (1, SNUFF.name),
    (6, BEAR.name),
    (3, CROWN.name),
    (2, VENTURE.name),
    (1, HERALD.name),
    (1, RIVAL.name),
    (1, JAILER.name),
];

/// A game of test decks in the starting player's precombat main phase. Each player holds a
/// land they never play, so each of their main phases asks them something and the game stops
/// there rather than passing for a player who could only pass.
fn game() -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for player in [g.me, g.them] {
        g.give(player, LAND.name, Zone::Hand);
    }
    g
}

/// The number of cards in `player`'s hand.
fn hand(g: &Game, player: Seat) -> u32 {
    g.s.zone(ZoneKey::Of(player, Zone::Hand)).count()
}

/// `player` casts `card` from their library in their own main phase, with nothing else
/// going on, and it and what it triggers resolve.
fn cast_now(g: &mut Game, player: Seat, card: &CardDef) {
    g.main(player);
    let slot = g.give(player, card.name, Zone::Hand);
    g.pick(cast(slot));
    while !g.s.stack().is_empty() || !g.s.triggers().is_empty() {
        g.choose(Choice(0));
    }
}

/// Resolves everything waiting and on the stack.
fn resolve_all(g: &mut Game) {
    while !g.s.stack().is_empty() || !g.s.triggers().is_empty() {
        g.decide();
        g.choose(Choice(0));
    }
}

/// Passes, declares no attackers and plays nothing until the turn after this one begins.
fn to_next_turn(g: &mut Game) {
    let active = g.s.turn().active();
    while g.s.turn().active() == active {
        g.decide();
        g.choose(Choice(0));
    }
}

/// Passes until the active player declares attackers, then declares `attackers`, each
/// attacking the other player, and stops with priority in the declare attackers step.
fn attack(g: &mut Game, attackers: &[Slot]) {
    while g.decide().kind != DecisionKind::Attacker {
        g.choose(Choice(0));
    }
    g.s.set_profile(Profile {
        breakpoint: Some(Breakpoint {
            turn: g.s.turn().number(),
            step: TurnStep::DeclareAttackers,
        }),
        ..Profile::EXACT
    });
    // Attackers are offered in the order of their slots, each after the one picked before.
    let mut attackers = attackers.to_vec();
    attackers.sort_unstable();
    for attacker in attackers {
        g.pick(Opt::attack(attacker));
        if g.decide().kind == DecisionKind::AttackTarget {
            g.pick(Opt::Defender(None));
        }
    }
    if g.decide().kind == DecisionKind::Attacker {
        g.pick(Opt::Done);
    }
}

/// Passes until `player` has lost life, which combat damage makes them do.
fn until_damaged(g: &mut Game, player: Seat) {
    let life = g.s.player(player).life();
    while g.s.player(player).life() == life {
        g.decide();
        g.choose(Choice(0));
    }
}

/// The bears `player` has on the battlefield.
fn bears(g: &Game, player: Seat) -> u32 {
    g.s.zone(ZoneKey::Of(player, Zone::Battlefield))
        .filter(|slot| g.s.definition_name(&g.t, slot) == BEAR.name)
        .count()
}

#[test]
fn the_monarch_draws_a_card_at_the_beginning_of_their_end_step() {
    let mut g = game();
    assert!(g.t.can(Capability::PlayerMarks));
    let me = g.me;
    cast_now(&mut g, me, &CROWN);
    assert_eq!(g.s.holder(PlayerDesignation::Monarch), Some(me));
    let before = hand(&g, me);
    to_next_turn(&mut g);
    assert_eq!(
        hand(&g, me),
        before + 1,
        "the monarch draws at their end step"
    );
    // The opponent's end step is not the monarch's.
    let them = g.them;
    let theirs = hand(&g, them);
    to_next_turn(&mut g);
    assert_eq!(hand(&g, them), theirs, "only the monarch draws");
}

#[test]
fn combat_damage_to_the_monarch_makes_the_creatures_controller_the_monarch() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    cast_now(&mut g, me, &CROWN);
    let bear = g.give(them, BEAR.name, Zone::Battlefield);
    to_next_turn(&mut g);
    assert_eq!(g.s.turn().active(), them);
    attack(&mut g, &[bear]);
    until_damaged(&mut g, me);
    resolve_all(&mut g);
    assert_eq!(g.s.holder(PlayerDesignation::Monarch), Some(them));
    // The new monarch draws at their end step, and the old one no longer does.
    let theirs = hand(&g, them);
    to_next_turn(&mut g);
    assert_eq!(hand(&g, them), theirs + 1);
    let mine = hand(&g, me);
    to_next_turn(&mut g);
    assert_eq!(hand(&g, me), mine, "the old monarch draws no more");
}

/// CR 608.2h: "if it's no longer in that zone ... the effect uses the object's last known
/// information." The creature is destroyed with the monarch's ability on the stack, and its
/// controller as it last was on the battlefield becomes the monarch.
#[test]
fn a_creature_that_dies_before_the_monarchs_ability_resolves_still_makes_its_controller_the_monarch()
 {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    cast_now(&mut g, me, &CROWN);
    let snuff = g.give(me, SNUFF.name, Zone::Hand);
    let bear = g.give(them, BEAR.name, Zone::Battlefield);
    to_next_turn(&mut g);
    attack(&mut g, &[bear]);
    until_damaged(&mut g, me);
    // The monarch answers the ability on the stack by destroying the creature.
    while g.s.stack().is_empty() || g.decide().player != me {
        g.decide();
        g.choose(Choice(0));
    }
    // The bear is the only creature, so it is the spell's target without a prompt.
    g.pick(cast(snuff));
    resolve_all(&mut g);
    assert_eq!(bears(&g, them), 0, "the bear is destroyed");
    assert_eq!(g.s.holder(PlayerDesignation::Monarch), Some(them));
}

#[test]
fn becoming_the_monarch_again_still_triggers_what_waits_for_it() {
    let mut g = game();
    let me = g.me;
    g.give(me, HERALD.name, Zone::Battlefield);
    let life = g.s.player(me).life();
    cast_now(&mut g, me, &CROWN);
    assert_eq!(g.s.player(me).life(), life + 1);
    cast_now(&mut g, me, &CROWN);
    assert_eq!(g.s.holder(PlayerDesignation::Monarch), Some(me));
    assert_eq!(
        g.s.player(me).life(),
        life + 2,
        "the monarch becoming the monarch again is an event of its own"
    );
}

#[test]
fn an_exile_until_an_opponent_becomes_the_monarch_ends_on_the_event() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    g.give(them, BEAR.name, Zone::Battlefield);
    cast_now(&mut g, them, &CROWN);
    cast_now(&mut g, me, &JAILER);
    assert_eq!(bears(&g, them), 0, "the jailer exiles the bear");
    assert_eq!(g.s.delayed().len(), 1);
    assert_eq!(
        g.s.holder(PlayerDesignation::Monarch),
        Some(them),
        "an opponent who already is the monarch does not end it"
    );
    cast_now(&mut g, me, &CROWN);
    assert_eq!(bears(&g, them), 0, "the jailer's controller is no opponent");
    cast_now(&mut g, them, &CROWN);
    assert_eq!(
        bears(&g, them),
        1,
        "it returns as an opponent becomes the monarch"
    );
    assert!(g.s.delayed().is_empty());
}

#[test]
fn the_initiative_moves_once_for_all_the_creatures_that_dealt_its_holder_damage() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    cast_now(&mut g, me, &VENTURE);
    assert_eq!(g.s.holder(PlayerDesignation::Initiative), Some(me));
    g.give(me, RIVAL.name, Zone::Battlefield);
    let attackers = [
        g.give(them, BEAR.name, Zone::Battlefield),
        g.give(them, BEAR.name, Zone::Battlefield),
    ];
    to_next_turn(&mut g);
    attack(&mut g, &attackers);
    let life = g.s.player(me).life();
    until_damaged(&mut g, me);
    resolve_all(&mut g);
    assert_eq!(g.s.holder(PlayerDesignation::Initiative), Some(them));
    assert_eq!(
        g.s.player(me).life(),
        life - 4 + 1,
        "the two creatures move the initiative once"
    );
}

/// The `PlayerMarks` store adds eight bytes to the state, and a game with no card that gives
/// a designation never writes it.
#[test]
fn a_game_without_designations_writes_nothing() {
    static PLAIN: CardTable = CardTable::new(&[&LAND, &BEAR]);
    assert_eq!(size_of::<State>(), STATE_BYTES);
    let mut g = Game::with(&PLAIN, &[(30, LAND.name), (10, BEAR.name)], Profile::EXACT);
    assert!(!g.t.can(Capability::PlayerMarks));
    let (me, them) = (g.me, g.them);
    let bear = g.give(them, BEAR.name, Zone::Battlefield);
    to_next_turn(&mut g);
    attack(&mut g, &[bear]);
    until_damaged(&mut g, me);
    for designation in PlayerDesignation::ALL {
        assert_eq!(g.s.holder(designation), None);
    }
}

const STATE_BYTES: usize = 20_472;

mod ascend;
