//! Speed ([CR 702.179]) and max speed ([CR 702.178]), with test-only cards: when a player gets
//! speed, when its inherent ability raises it, and what a max speed ability does at speed 4.
//!
//! [CR 702.179]: https://yawgatog.com/resources/magic-rules/#R702179
//! [CR 702.178]: https://yawgatog.com/resources/magic-rules/#R702178

use vellum_card::effect::build::{gain_life, lose_life, this};
use vellum_card::{Effect, LayerSpec, Modification};

use super::LAND;
use super::cast::{Game, cast, index_of};
use crate::facade::card::{Ability, CardDef, Cost, Face, ManaCost, ObjectAbility, Players, Types};
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::{TurnFlag, Zone};
use crate::facade::zone::Place;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

static PLUS_ONE_PLUS_TWO: LayerSpec = LayerSpec {
    affected: this(),
    condition: None,
    modifications: &[Modification::ModifyPt(1, 2)],
};

/// A free 2/1 with "Start your engines!" and "Max speed — This creature gets +1/+2." (as
/// Walking Sarcophagus reads).
static RACER: CardDef = vellum_card::card(
    "Test Racer",
    &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::ARTIFACT.union(Types::CREATURE))
        .power_toughness(2, 1)
        .abilities(&[
            Ability::start_your_engines(),
            Ability::max_speed(Ability::static_ability(&PLUS_ONE_PLUS_TWO)),
        ])],
);

static GAIN_ONE: Effect = gain_life(Players::You, 1);

/// A free artifact with start your engines! and "Max speed — {0}: You gain 1 life." (as
/// Avishkar Raceway's max speed ability is activated).
static RACEWAY: CardDef = vellum_card::card(
    "Test Raceway",
    &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::ARTIFACT)
        .abilities(&[
            Ability::start_your_engines(),
            Ability::max_speed(Ability::activated(Cost::mana(ManaCost::NONE)).effect(&GAIN_ONE)),
        ])],
);

static EACH_OPPONENT_LOSES_ONE: Effect = lose_life(Players::EachOpponent, 1);

/// A free instant: "Each opponent loses 1 life."
static DRAIN: CardDef = vellum_card::card(
    "Test Drain",
    &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell().effect(&EACH_OPPONENT_LOSES_ONE)])],
);

/// A free instant: "Your speed increases by 1."
static BOOST: CardDef = vellum_card::card(
    "Test Boost",
    &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell().effect(&Effect::ChangeSpeed {
            player: Players::You,
            by: 1,
        })])],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &RACER, &RACEWAY, &DRAIN, &BOOST]);
const DECK: &Decklist = &[
    (20, LAND.name),
    (2, RACER.name),
    (1, RACEWAY.name),
    (4, DRAIN.name),
    (2, BOOST.name),
];

/// A game with no card that gives a player speed.
static PLAIN_CARDS: CardTable = CardTable::new(&[&LAND, &DRAIN]);
const PLAIN_DECK: &Decklist = &[(20, LAND.name), (4, DRAIN.name)];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// A game in the starting player's first main phase with a racer of theirs on the
/// battlefield, and with `theirs` one of the opponent's too, after the state-based actions gave
/// each racer's controller speed. The starting player holds a Test Drain, so that their
/// priority in the main phase is not passed for them.
fn with_racers(theirs: bool) -> (Game, Slot) {
    let mut g = game();
    let racer = g.give(g.me, RACER.name, Zone::Battlefield);
    if theirs {
        g.give(g.them, RACER.name, Zone::Battlefield);
    }
    g.give(g.me, DRAIN.name, Zone::Hand);
    let _ = g.decide();
    (g, racer)
}

fn with_racer() -> (Game, Slot) {
    with_racers(false)
}

/// `player` casts `spell` from their hand, and both players pass so that it resolves.
fn cast_and_resolve(g: &mut Game, player: Seat, spell: &CardDef) {
    let slot = g.give(player, spell.name, Zone::Hand);
    g.pick(cast(slot));
    g.pass_both();
}

/// Resolves what is on the stack, triggers included, until it is empty at a decision.
fn resolve_all(g: &mut Game) {
    loop {
        let _ = g.decide();
        if g.s.stack().is_empty() {
            return;
        }
        g.pass_both();
    }
}

/// Answers every decision with its first option, which passes priority, until it is
/// `player`'s turn, and stops at their first decision.
fn until_turn_of(g: &mut Game, player: Seat) {
    loop {
        let _ = g.decide();
        if g.s.turn().active() == player {
            return;
        }
        g.choose(Choice(0));
    }
}

fn pt(g: &Game, slot: Slot) -> (i8, i8) {
    (g.s.power(&g.t, slot), g.s.toughness(&g.t, slot))
}

/// The rule [CR 704.5aa]: "If a player controls a permanent with start your engines! and that
/// player has no speed, that player's speed becomes 1." The other player has none.
///
/// [CR 704.5aa]: https://yawgatog.com/resources/magic-rules/#R7045aa
#[test]
fn speed_becomes_one_for_the_controller_of_a_start_your_engines_permanent() {
    let mut g = game();
    assert_eq!(g.s.speed(g.me), 0);
    g.give(g.me, RACER.name, Zone::Battlefield);
    let _ = g.decide();
    assert_eq!((g.s.speed(g.me), g.s.speed(g.them)), (1, 0));
}

/// See [CR 702.179b]: a speed set stays, whatever happens to the permanent that set it.
///
/// [CR 702.179b]: https://yawgatog.com/resources/magic-rules/#R702179b
#[test]
fn speed_stays_after_the_permanent_leaves() {
    let (mut g, racer) = with_racer();
    g.s.move_object(
        &mut crate::facade::replacement::event::Sink::off(),
        racer,
        Zone::Graveyard,
        Place::Top,
    )
    .unwrap();
    let _ = g.decide();
    assert_eq!(g.s.speed(g.me), 1);
}

/// See [CR 702.179d]: "This ability triggers only once each turn." The first loss raises the
/// speed, and the second in the same turn does nothing.
///
/// [CR 702.179d]: https://yawgatog.com/resources/magic-rules/#R702179d
#[test]
fn two_losses_in_one_turn_raise_speed_once() {
    let (mut g, _) = with_racer();
    let me = g.me;
    cast_and_resolve(&mut g, me, &DRAIN);
    resolve_all(&mut g);
    assert_eq!(g.s.speed(me), 2);
    assert!(g.s.turn_flagged(TurnFlag::SpeedIncreased, me));
    cast_and_resolve(&mut g, me, &DRAIN);
    resolve_all(&mut g);
    assert_eq!(g.s.speed(me), 2);
    assert_eq!(i64::from(g.s.player(g.them).life()), 18);
}

/// See [CR 702.179d]: "during your turn". P0 makes P1 lose life during P1's turn, which
/// raises neither player's speed.
///
/// [CR 702.179d]: https://yawgatog.com/resources/magic-rules/#R702179d
#[test]
fn a_loss_during_the_opponents_turn_raises_nothing() {
    let (mut g, _) = with_racer();
    let (me, them) = (g.me, g.them);
    until_turn_of(&mut g, them);
    // P1 passes, so P0 has priority with an empty stack.
    g.choose(Choice(0));
    cast_and_resolve(&mut g, me, &DRAIN);
    resolve_all(&mut g);
    assert_eq!(i64::from(g.s.player(them).life()), 19);
    assert_eq!((g.s.speed(me), g.s.speed(them)), (1, 0));
}

/// See [CR 702.179d]: "if your speed is less than 4". At speed 4 a loss triggers nothing, so
/// nothing waits for the stack and the turn is not marked.
///
/// [CR 702.179d]: https://yawgatog.com/resources/magic-rules/#R702179d
#[test]
fn max_speed_does_not_trigger() {
    let (mut g, _) = with_racer();
    let me = g.me;
    g.s.set_speed(&g.t, me, 4);
    cast_and_resolve(&mut g, me, &DRAIN);
    let _ = g.decide();
    assert!(g.s.stack().is_empty());
    assert!(!g.s.turn_flagged(TurnFlag::SpeedIncreased, me));
    assert_eq!(g.s.speed(me), 4);
}

/// The intervening "if" (see CR 603.4) is read again as the trigger resolves: another
/// increase that resolved first took the speed to 4, and the trigger leaves it there.
#[test]
fn the_trigger_reads_its_condition_again_on_resolution() {
    let (mut g, _) = with_racer();
    let me = g.me;
    g.s.set_speed(&g.t, me, 3);
    cast_and_resolve(&mut g, me, &DRAIN);
    let _ = g.decide();
    assert_eq!(
        g.s.stack().len(),
        1,
        "the speed's trigger waits on the stack"
    );
    // In response, P0 raises their speed to 4.
    let boost = g.give(me, BOOST.name, Zone::Hand);
    g.pick(cast(boost));
    g.pass_both();
    assert_eq!(g.s.speed(me), 4);
    resolve_all(&mut g);
    assert_eq!(g.s.speed(me), 4);
}

/// The rule [CR 702.178a]: "“Max speed — [Ability]” means “As long as your speed is 4, this
/// object has ‘[Ability].’”" The racer is 2/1 at speed 3 and 3/3 at speed 4.
///
/// [CR 702.178a]: https://yawgatog.com/resources/magic-rules/#R702178a
#[test]
fn a_max_speed_static_ability_applies_at_exactly_four() {
    let (mut g, racer) = with_racer();
    let me = g.me;
    g.s.set_speed(&g.t, me, 3);
    let _ = g.decide();
    assert_eq!(pt(&g, racer), (2, 1));
    g.s.set_speed(&g.t, me, 4);
    let _ = g.decide();
    assert_eq!(pt(&g, racer), (3, 3));
}

/// See [CR 702.178a]: the raceway has its max speed ability, and so can activate it, only at
/// speed 4.
///
/// [CR 702.178a]: https://yawgatog.com/resources/magic-rules/#R702178a
#[test]
fn a_max_speed_activated_ability_is_offered_only_at_four() {
    let mut g = game();
    let raceway = g.give(g.me, RACEWAY.name, Zone::Battlefield);
    let activate = Opt::Activate {
        slot: raceway,
        ability: ObjectAbility::own(1),
    };
    let me = g.me;
    for (speed, offered) in [(1, false), (3, false), (4, true)] {
        g.s.set_speed(&g.t, me, speed);
        let d = g.current();
        assert_eq!(d.kind, DecisionKind::Priority);
        assert_eq!(
            index_of(&d, activate).is_some(),
            offered,
            "at speed {speed}"
        );
    }
}

/// Each player's speed is their own (see CR 702.179d): in P1's turn, P1 makes P0 lose life,
/// which raises P1's speed and not P0's.
#[test]
fn both_players_have_their_own_speed() {
    let (mut g, _) = with_racers(true);
    let (me, them) = (g.me, g.them);
    assert_eq!((g.s.speed(me), g.s.speed(them)), (1, 1));
    g.main(them);
    cast_and_resolve(&mut g, them, &DRAIN);
    resolve_all(&mut g);
    assert_eq!((g.s.speed(me), g.s.speed(them)), (1, 2));
}

/// A game with no card that gives a player speed keeps no speed and no mark of an increase,
/// and its table holds no ability of speed.
#[test]
fn a_game_without_speed_writes_none() {
    let mut g = Game::with(&PLAIN_CARDS, PLAIN_DECK, Profile::EXACT);
    let me = g.me;
    assert!(g.t.speed_card::<crate::facade::layout::Small>().is_none());
    cast_and_resolve(&mut g, me, &DRAIN);
    resolve_all(&mut g);
    g.s.set_speed(&g.t, me, 2);
    assert_eq!((g.s.speed(me), g.s.speed(g.them)), (0, 0));
    assert!(!g.s.turn_flagged(TurnFlag::SpeedIncreased, me));
}
