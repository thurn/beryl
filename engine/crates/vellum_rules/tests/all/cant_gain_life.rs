//! "Can't gain life" (`PlayerRules::CANT_GAIN_LIFE`): a static rule change while its source is
//! on the battlefield, and the same change from a resolving effect for a turn or for the rest
//! of the game. A gain of life does nothing for such a player, and the spell or ability that
//! would have made it still resolves (CR 119.7).

use vellum_card::effect::build::{
    deal_damage_to, draw, gain_life, if_then, lose_life, sequence, target, target_player, you,
};
use vellum_card::prelude::cant_gain_life;
use vellum_card::{
    Ability, AbilityIx, Amount, CardDef, Condition, Cost, Duration, Effect, Face, Governed,
    Keywords, ObjectAbility, PlayerRules, Players, Recipients, RuleChange, TargetSpec, TurnStep,
    Types, When,
};

use vellum_kernel::two_player::TwoPlayerSeat as _;

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::Zone;
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile, turn};

const fn card(name: &'static str, face: &'static Face) -> CardDef {
    vellum_card::prelude::card(name, std::slice::from_ref(face))
}

const fn rule(players: Players, what: PlayerRules) -> RuleChange {
    RuleChange {
        players,
        what: Governed::Player(what),
        when: When::AsUsual,
    }
}

/// "Players can't gain life."
static LOCK: CardDef = card(
    "Test Life Lock",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(
            &const { rule(Players::EachPlayer, PlayerRules::CANT_GAIN_LIFE) },
        )]),
);

/// "Your opponents can't gain life."
static OPPONENTS_LOCK: CardDef = card(
    "Test Opponents Lock",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(
            &const { rule(Players::EachOpponent, PlayerRules::CANT_GAIN_LIFE) },
        )]),
);

/// "Your life total can't change."
static STILL: CardDef = card(
    "Test Still Life",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(
            &const { rule(Players::You, PlayerRules::LIFE_CANT_CHANGE) },
        )]),
);

/// "You gain 3 life. Draw a card."
static HEAL: CardDef = card(
    "Test Heal",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&sequence(&[gain_life(you(), 3), draw(you(), 1)]))]),
);

/// "You lose 2 life."
static DRAIN: CardDef = card(
    "Test Drain",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&lose_life(you(), 2))]),
);

/// "Players can't gain life this turn."
static TURN_BAN: CardDef = card(
    "Test Turn Ban",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[
            Ability::spell().effect(&cant_gain_life(Players::EachPlayer, Duration::EndOfTurn))
        ]),
);

/// Stigma Lasher's shape: "{T}: Target player can't gain life for the rest of the game."
static BRANDER: CardDef = card(
    "Test Brander",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)
        .abilities(&[Ability::activated(Cost::TAP)
            .target(&TargetSpec::player())
            .effect(&cant_gain_life(target_player(), Duration::Indefinite))]),
);

/// "Lifelink. {T}: This creature deals 2 damage to target player."
static LIFELINKER: CardDef = card(
    "Test Lifelinker",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)
        .keywords(Keywords::LIFELINK)
        .abilities(&[Ability::activated(Cost::TAP)
            .target(&TargetSpec::player())
            .effect(&deal_damage_to(target_player(), 2))]),
);

/// Screaming Nemesis's shape: "This spell deals 2 damage to any target. If a player is dealt
/// damage this way, they can't gain life for the rest of the game."
static SCORCH: CardDef = card(
    "Test Scorch",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::any_target())
            .effect(&sequence(&[
                Effect::DealDamage {
                    to: Recipients::Both(target_player(), target()),
                    amount: Amount::Fixed(2),
                },
                if_then(
                    Condition::Did,
                    &cant_gain_life(target_player(), Duration::Indefinite),
                ),
            ]))]),
);

/// A 3/3 creature, which 2 damage does not destroy.
static BEAR: CardDef = card(
    "Test Big Bear",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(3, 3),
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &LOCK,
    &OPPONENTS_LOCK,
    &STILL,
    &HEAL,
    &DRAIN,
    &TURN_BAN,
    &BRANDER,
    &LIFELINKER,
    &SCORCH,
    &BEAR,
]);

const DECK: &Decklist = &[
    (30, "Test Land"),
    (1, "Test Life Lock"),
    (1, "Test Opponents Lock"),
    (1, "Test Still Life"),
    (4, "Test Heal"),
    (2, "Test Drain"),
    (1, "Test Turn Ban"),
    (1, "Test Brander"),
    (1, "Test Lifelinker"),
    (2, "Test Scorch"),
    (1, "Test Big Bear"),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn life(g: &Game, player: Seat) -> i64 {
    vellum_kernel::Number::to_i64(g.s.player(player).life())
}

/// `player` casts `name` from their library, choosing `target` when asked, and both players
/// pass until it resolves.
fn resolve(g: &mut Game, player: Seat, name: &str, target: Option<Opt>) {
    if g.s.turn().active() != player {
        g.main(player);
    }
    let spell = g.give(player, name, Zone::Hand);
    g.pick(cast(spell));
    if let Some(target) = target {
        g.pick(target);
    }
    g.pass_both();
    assert!(g.s.stack().is_empty());
}

/// `player` activates the first ability of `source`, targeting `target`, and it resolves.
fn activate(g: &mut Game, player: Seat, source: Slot, target: Seat) {
    if g.s.turn().active() != player {
        g.main(player);
    }
    g.pick(Opt::Activate {
        slot: source,
        ability: ObjectAbility::Own(AbilityIx::new(0)),
    });
    g.pick(Opt::Player(target));
    g.pass_both();
    assert!(g.s.stack().is_empty());
}

/// Ends `active`'s turn through its end and cleanup steps, then gives the next player their
/// precombat main phase.
fn next_turn(g: &mut Game, active: Seat) {
    g.at(active, TurnStep::End);
    turn::end_step(&mut g.s, &g.t, &mut g.x.events).unwrap();
    turn::begin_turn(&mut g.s, &g.t, &mut g.x.events).unwrap();
    // The cleanup step's check for a second cleanup is done.
    g.s.set_cleanup_check(false);
    g.main(active.opponent());
}

#[test]
fn a_gain_life_spell_resolves_without_the_gain_and_its_other_instructions_happen() {
    let mut g = game();
    let me = g.me;
    g.give(g.them, LOCK.name, Zone::Battlefield);
    let hand =
        g.s.zone(crate::facade::state::ZoneKey::Of(me, Zone::Hand))
            .count();
    resolve(&mut g, me, HEAL.name, None);
    assert_eq!(life(&g, me), 20);
    let after =
        g.s.zone(crate::facade::state::ZoneKey::Of(me, Zone::Hand))
            .count();
    assert_eq!(after, hand + 1, "the spell still draws a card");
    assert_eq!(g.s.check_invariants(&g.t), Ok(()));
}

#[test]
fn lifelink_damage_is_dealt_and_its_controller_gains_nothing() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    g.give(them, LOCK.name, Zone::Battlefield);
    let source = g.give(me, LIFELINKER.name, Zone::Battlefield);
    activate(&mut g, me, source, them);
    assert_eq!(life(&g, them), 18, "the damage is still dealt");
    assert_eq!(life(&g, me), 20);
}

#[test]
fn the_opponents_only_rule_leaves_its_controller_free_to_gain_life() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    g.give(me, OPPONENTS_LOCK.name, Zone::Battlefield);
    resolve(&mut g, me, HEAL.name, None);
    assert_eq!(life(&g, me), 23);
    resolve(&mut g, them, HEAL.name, None);
    assert_eq!(life(&g, them), 20);
}

#[test]
fn the_static_rule_ends_when_its_source_leaves() {
    let mut g = game();
    let me = g.me;
    let lock = g.give(g.them, LOCK.name, Zone::Battlefield);
    resolve(&mut g, me, HEAL.name, None);
    assert_eq!(life(&g, me), 20);
    g.s.move_object(
        &mut crate::facade::replacement::event::Sink::off(),
        lock,
        Zone::Graveyard,
        crate::facade::zone::Place::Top,
    )
    .unwrap();
    resolve(&mut g, me, HEAL.name, None);
    assert_eq!(life(&g, me), 23);
}

#[test]
fn the_rule_for_the_rest_of_the_game_survives_its_source_leaving() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let brander = g.give(me, BRANDER.name, Zone::Battlefield);
    activate(&mut g, me, brander, them);
    g.s.move_object(
        &mut crate::facade::replacement::event::Sink::off(),
        brander,
        Zone::Graveyard,
        crate::facade::zone::Place::Top,
    )
    .unwrap();
    next_turn(&mut g, me);
    next_turn(&mut g, them);
    resolve(&mut g, them, HEAL.name, None);
    assert_eq!(life(&g, them), 20, "they still can't gain life");
    resolve(&mut g, me, HEAL.name, None);
    assert_eq!(life(&g, me), 23, "the rule is only on the target");
}

#[test]
fn the_rule_for_this_turn_ends_at_cleanup() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    resolve(&mut g, me, TURN_BAN.name, None);
    resolve(&mut g, me, HEAL.name, None);
    assert_eq!(life(&g, me), 20);
    next_turn(&mut g, me);
    resolve(&mut g, them, HEAL.name, None);
    assert_eq!(life(&g, them), 23);
}

#[test]
fn a_life_total_that_cant_change_still_loses_no_life() {
    let mut g = game();
    let me = g.me;
    g.give(me, STILL.name, Zone::Battlefield);
    g.give(g.them, LOCK.name, Zone::Battlefield);
    resolve(&mut g, me, DRAIN.name, None);
    assert_eq!(life(&g, me), 20);
    resolve(&mut g, me, HEAL.name, None);
    assert_eq!(life(&g, me), 20);
}

#[test]
fn damage_to_a_player_makes_the_rule_change_and_damage_to_a_creature_does_not() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let bear = g.give(them, BEAR.name, Zone::Battlefield);
    let spell = g.give(me, SCORCH.name, Zone::Hand);
    g.pick(cast(spell));
    g.pick(Opt::Object(bear));
    g.pass_both();
    assert_eq!(g.s.object(bear).damage(), 2);
    resolve(&mut g, them, HEAL.name, None);
    assert_eq!(life(&g, them), 23, "damage to a creature changes no rule");

    resolve(&mut g, me, SCORCH.name, Some(Opt::Player(them)));
    assert_eq!(life(&g, them), 21);
    resolve(&mut g, them, HEAL.name, None);
    assert_eq!(
        life(&g, them),
        21,
        "the player dealt damage can't gain life"
    );
    assert_eq!(g.current().kind, DecisionKind::Priority);
}
