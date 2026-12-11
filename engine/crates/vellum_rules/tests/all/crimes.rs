//! Crimes (CR 700.13): a player commits one as they cast a spell, activate an ability or put a
//! triggered ability on the stack that targets an opponent, something an opponent controls or
//! a card in an opponent's graveyard. A copy of a spell is not cast and commits none. And
//! "This ability triggers only once each turn" on the ability that listens for crimes.
//!
//! A witness gains its controller 10 life for each crime they commit, so a life total counts
//! the crimes; a hustler gains 1 life, and triggers only once each turn.

use vellum_card::effect::build::{
    counter, exile, gain_life, lose_life, sequence, target, target_player, you,
};
use vellum_card::{
    Ability, AbilityIx, Amount, CardDef, Cost, Effect, Face, Filter, ObjectAbility, Objects,
    Recipients, SpecIx, TargetKind, TargetSpec, Trigger, TurnStep, Types,
};
use vellum_kernel::two_player::TwoPlayerSeat as _;

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile, turn};

const fn card(name: &'static str, face: &'static Face) -> CardDef {
    vellum_card::prelude::card(name, std::slice::from_ref(face))
}

/// "This deals 1 damage to any target."
const PING_EFFECT: Effect = Effect::DealDamage {
    to: Recipients::Both(target_player(), target()),
    amount: Amount::Fixed(1),
};

/// "Whenever you commit a crime, you gain 10 life."
static WITNESS: CardDef = card(
    "Test Witness",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[
            Ability::triggered(&Trigger::YOU_COMMIT_A_CRIME).effect(&gain_life(you(), 10))
        ]),
);

/// Blood Hustler's shape: "Whenever you commit a crime, you gain 1 life. This ability triggers
/// only once each turn."
static HUSTLER: CardDef = card(
    "Test Hustler",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)
        .abilities(&[Ability::triggered(&Trigger::YOU_COMMIT_A_CRIME)
            .effect(&gain_life(you(), 1))
            .triggers_once_each_turn()]),
);

/// "This spell deals 1 damage to any target."
static PING: CardDef = card(
    "Test Ping",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::any_target())
            .effect(&PING_EFFECT)]),
);

/// "Target player loses 1 life. Exile target card from a graveyard."
static RAID: CardDef = card(
    "Test Raid",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .targeting(&[
                TargetSpec::player(),
                TargetSpec::graveyard_card(Filter::Any),
            ])
            .effect(&sequence(&[
                lose_life(target_player(), 1),
                exile(Objects::Target(SpecIx::new(1))),
            ]))]),
);

/// "Exile target card from a graveyard."
static BURY: CardDef = card(
    "Test Bury",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::graveyard_card(Filter::Any))
            .effect(&exile(target()))]),
);

/// "Counter target spell."
static NEGATE: CardDef = card(
    "Test Negate",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&counter(target()))]),
);

/// "You gain 1 life." No target.
static SOOTHE: CardDef = card(
    "Test Soothe",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell().effect(&gain_life(you(), 1))]),
);

/// "Copy target spell."
static COPY: CardDef = card(
    "Test Copy",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::one(TargetKind::Spell, Filter::Any))
            .effect(&Effect::CopySpell {
                spells: Objects::Target(SpecIx::new(0)),
                count: Amount::Fixed(1),
                except: None,
                new_targets: false,
            })]),
);

/// "{T}: This creature deals 1 damage to any target."
static SNIPER: CardDef = card(
    "Test Sniper",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)
        .abilities(&[Ability::activated(Cost::TAP)
            .target(&TargetSpec::any_target())
            .effect(&PING_EFFECT)]),
);

/// "When this creature enters, it deals 1 damage to any target."
static HERALD: CardDef = card(
    "Test Herald",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)
        .abilities(&[Ability::triggered(&Trigger::ENTERS)
            .target(&TargetSpec::any_target())
            .effect(&PING_EFFECT)]),
);

/// A 2/2 creature with nothing else.
static BEAR: CardDef = card(
    "Test Crime Bear",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(2, 2),
);

static CARDS: CardTable = CardTable::new(&[
    &LAND, &WITNESS, &HUSTLER, &PING, &RAID, &BURY, &NEGATE, &SOOTHE, &COPY, &SNIPER, &HERALD,
    &BEAR,
]);

const DECK: &Decklist = &[
    (30, "Test Land"),
    (1, "Test Witness"),
    (2, "Test Hustler"),
    (4, "Test Ping"),
    (1, "Test Raid"),
    (1, "Test Bury"),
    (1, "Test Negate"),
    (1, "Test Soothe"),
    (1, "Test Copy"),
    (1, "Test Sniper"),
    (1, "Test Herald"),
    (2, "Test Crime Bear"),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn life(g: &Game, player: Seat) -> i64 {
    vellum_kernel::Number::to_i64(g.s.player(player).life())
}

/// Both players pass until the stack is empty.
fn settle(g: &mut Game) {
    while !g.s.stack().is_empty() {
        g.pass_both();
    }
}

/// `player` casts `name` from their library, choosing `targets` in order, and both players
/// pass until it and what it triggered have resolved.
fn resolve(g: &mut Game, player: Seat, name: &str, targets: &[Opt]) {
    if g.s.turn().active() != player {
        g.main(player);
    }
    let spell = g.give(player, name, Zone::Hand);
    g.pick(cast(spell));
    for &target in targets {
        aim(g, target);
    }
    settle(g);
}

/// Chooses `target` for the target decision open now, unless the game took a sole legal
/// target itself. A choice among objects alone is answered with the object.
fn aim(g: &mut Game, target: Opt) {
    if g.current().kind != DecisionKind::Target {
        return;
    }
    match target {
        Opt::Object(slot) if g.decide().candidates.option(Choice(0)).is_none() => {
            g.pick_object(slot);
        }
        target => g.pick(target),
    }
}

/// Ends `active`'s turn through its end and cleanup steps, then gives the next player their
/// precombat main phase.
fn next_turn(g: &mut Game, active: Seat) {
    g.at(active, TurnStep::End);
    turn::end_step(&mut g.s, &g.t, &mut g.x.events).unwrap();
    turn::begin_turn(&mut g.s, &g.t, &mut g.x.events).unwrap();
    g.s.set_cleanup_check(false);
    g.main(active.opponent());
}

/// A game with a witness on `me`'s battlefield.
fn witnessed() -> (Game, Seat, Seat) {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    g.give(me, WITNESS.name, Zone::Battlefield);
    (g, me, them)
}

/// A card of `player`'s put into their graveyard.
fn in_graveyard(g: &mut Game, player: Seat) -> Slot {
    g.give(player, BEAR.name, Zone::Graveyard)
}

#[test]
fn targeting_an_opponent_is_a_crime() {
    let (mut g, me, them) = witnessed();
    resolve(&mut g, me, PING.name, &[Opt::Player(them)]);
    assert_eq!(life(&g, them), 19);
    assert_eq!(life(&g, me), 30);
}

#[test]
fn targeting_a_creature_an_opponent_controls_is_a_crime() {
    let (mut g, me, them) = witnessed();
    let bear = g.give(them, BEAR.name, Zone::Battlefield);
    resolve(&mut g, me, PING.name, &[Opt::Object(bear)]);
    assert_eq!(life(&g, me), 30);
}

#[test]
fn targeting_a_card_in_an_opponents_graveyard_is_a_crime() {
    let (mut g, me, them) = witnessed();
    let card = in_graveyard(&mut g, them);
    resolve(&mut g, me, BURY.name, &[Opt::Object(card)]);
    assert_eq!(g.s.object(card).zone(), Zone::Exile);
    assert_eq!(life(&g, me), 30);
}

#[test]
fn targeting_a_spell_an_opponent_controls_is_a_crime() {
    let (mut g, me, them) = witnessed();
    g.main(them);
    let soothe = g.give(them, SOOTHE.name, Zone::Hand);
    g.pick(cast(soothe));
    // They pass, and their spell waits for an answer from me.
    g.choose(Choice(0));
    let negate = g.give(me, NEGATE.name, Zone::Hand);
    g.pick(cast(negate));
    assert_eq!(g.current().kind, DecisionKind::Priority);
    settle(&mut g);
    assert_eq!(life(&g, them), 20, "their spell was countered");
    assert_eq!(life(&g, me), 30);
}

#[test]
fn targeting_only_your_own_things_is_no_crime() {
    let (mut g, me, _) = witnessed();
    let bear = g.give(me, BEAR.name, Zone::Battlefield);
    resolve(&mut g, me, PING.name, &[Opt::Object(bear)]);
    resolve(&mut g, me, PING.name, &[Opt::Player(me)]);
    let card = in_graveyard(&mut g, me);
    resolve(&mut g, me, BURY.name, &[Opt::Object(card)]);
    resolve(&mut g, me, SOOTHE.name, &[]);
    assert_eq!(
        life(&g, me),
        20,
        "1 damage to me, 1 life from the untargeted spell"
    );
}

#[test]
fn a_spell_with_two_opponent_targets_is_one_crime() {
    let (mut g, me, them) = witnessed();
    let card = in_graveyard(&mut g, them);
    resolve(
        &mut g,
        me,
        RAID.name,
        &[Opt::Player(them), Opt::Object(card)],
    );
    assert_eq!(life(&g, them), 19);
    assert_eq!(life(&g, me), 30, "one crime, however many targets");
}

#[test]
fn an_activated_ability_that_targets_an_opponent_is_a_crime() {
    let (mut g, me, them) = witnessed();
    let sniper = g.give(me, SNIPER.name, Zone::Battlefield);
    g.pick(Opt::Activate {
        slot: sniper,
        ability: ObjectAbility::Own(AbilityIx::new(0)),
    });
    g.pick(Opt::Player(them));
    settle(&mut g);
    assert_eq!(life(&g, them), 19);
    assert_eq!(life(&g, me), 30);
}

#[test]
fn a_triggered_ability_that_targets_an_opponent_is_a_crime() {
    let (mut g, me, them) = witnessed();
    let herald = g.give(me, HERALD.name, Zone::Hand);
    g.pick(cast(herald));
    g.pass_both();
    // The enters ability asks for its target as it is put on the stack.
    assert_eq!(g.current().kind, DecisionKind::Target);
    g.pick(Opt::Player(them));
    settle(&mut g);
    assert_eq!(life(&g, them), 19);
    assert_eq!(life(&g, me), 30);
}

#[test]
fn a_copy_of_a_spell_that_targets_an_opponent_commits_no_crime() {
    let (mut g, me, them) = witnessed();
    let ping = g.give(me, PING.name, Zone::Hand);
    g.pick(cast(ping));
    g.pick(Opt::Player(them));
    // The crime's trigger resolves first, with the spell still on the stack.
    g.pass_both();
    assert_eq!(life(&g, me), 30);
    let copy = g.give(me, COPY.name, Zone::Hand);
    // The spell is the copy spell's one legal target, which the game takes.
    g.pick(cast(copy));
    settle(&mut g);
    assert_eq!(life(&g, them), 18, "the spell and its copy each dealt 1");
    assert_eq!(
        life(&g, me),
        30,
        "the copy spell targets my spell, the copy is not cast"
    );
}

#[test]
fn the_opponents_crime_does_not_trigger_my_ability() {
    let (mut g, me, them) = witnessed();
    resolve(&mut g, them, PING.name, &[Opt::Player(me)]);
    assert_eq!(life(&g, me), 19);
}

#[test]
fn an_ability_that_triggers_only_once_each_turn_ignores_a_second_crime_that_turn() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    g.give(me, HUSTLER.name, Zone::Battlefield);
    resolve(&mut g, me, PING.name, &[Opt::Player(them)]);
    assert_eq!(life(&g, me), 21);
    resolve(&mut g, me, PING.name, &[Opt::Player(them)]);
    assert_eq!(
        life(&g, me),
        21,
        "the second crime this turn does not trigger it"
    );
    next_turn(&mut g, me);
    next_turn(&mut g, them);
    resolve(&mut g, me, PING.name, &[Opt::Player(them)]);
    assert_eq!(life(&g, me), 22, "it triggers again the next turn");
    assert_eq!(g.s.check_invariants(&g.t), Ok(()));
}

#[test]
fn two_permanents_with_the_ability_each_trigger_once_each_turn() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    g.give(me, HUSTLER.name, Zone::Battlefield);
    g.give(me, HUSTLER.name, Zone::Battlefield);
    let ping = g.give(me, PING.name, Zone::Hand);
    g.pick(cast(ping));
    g.pick(Opt::Player(them));
    // The two triggers wait for their controller to order them.
    while g.current().kind == DecisionKind::TriggerOrder {
        g.choose(Choice(0));
    }
    settle(&mut g);
    assert_eq!(life(&g, me), 22);
    resolve(&mut g, me, PING.name, &[Opt::Player(them)]);
    assert_eq!(life(&g, me), 22);
}
