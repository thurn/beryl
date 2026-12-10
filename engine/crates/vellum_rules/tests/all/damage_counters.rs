//! Infect and wither: damage dealt as -1/-1 counters and poison counters (see CR 120.3b,
//! CR 120.3d, CR 702.80, CR 702.90), with test-only cards.
//!
//! Implements: none. Exercises damage from sources with infect and wither.

use vellum_card::phrases::creature_you_control;
use vellum_card::{
    Ability, CardDef, Cost, CounterKind, Effect, Face, Keywords, ObjectAbility, PreventSide,
    Prevention, Recipients, Replacement, Rewrite, Types,
};

use super::events::with_game;
use super::{LAND, cast::Game};
use crate::facade::actions::destroy::destroy;
use crate::facade::combat::damage;
use crate::facade::continuous;
use crate::facade::decision::DecisionKind;
use crate::facade::ids::{Seat, Slot};
use crate::facade::next;
use crate::facade::replacement::event::{self, Reason, Recipient, Sink};
use crate::facade::state::{Continuous, Duration, Zone};
use crate::facade::table::Capability;
use crate::facade::zones::counters;
use crate::facade::{CardTable, Choice, Decklist, Opt, Profile, Replay, Scratch, Step, TurnStep};
use vellum_card::effect::build::you;

const fn creature(power: i8, toughness: i8, keywords: Keywords) -> Face {
    Face {
        types: Types::CREATURE,
        power: Some(power),
        toughness: Some(toughness),
        keywords,
        ..Face::EMPTY
    }
}

const fn card(name: &'static str, face: &'static Face) -> CardDef {
    CardDef {
        name,
        shape: vellum_card::definition::Shape::Single,
        faces: std::slice::from_ref(face),
        tokens: &[],
    }
}

static INFECT: CardDef = card("Test Infect", &creature(2, 2, Keywords::INFECT));
static WITHER: CardDef = card("Test Wither", &creature(3, 2, Keywords::WITHER));
static LIFELINK: CardDef = card(
    "Test Infect Lifelink",
    &creature(2, 2, Keywords::INFECT.union(Keywords::LIFELINK)),
);
static DEATHTOUCH: CardDef = card(
    "Test Wither Deathtouch",
    &creature(1, 1, Keywords::WITHER.union(Keywords::DEATHTOUCH)),
);
static BEAR: CardDef = card("Test Bear", &creature(2, 2, Keywords::NONE));
static GIANT: CardDef = card("Test Giant", &creature(5, 5, Keywords::NONE));

/// A creature that is also a planeswalker, with loyalty 5.
static GIDEON: CardDef = CardDef {
    name: "Test Creature Walker",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE.union(Types::PLANESWALKER),
        power: Some(2),
        toughness: Some(4),
        loyalty: Some(5),
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A planeswalker with loyalty 5.
static WALKER: CardDef = CardDef {
    name: "Test Walker",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::PLANESWALKER,
        loyalty: Some(5),
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "If one or more -1/-1 counters would be put on a creature you control, that many plus one
/// -1/-1 counters are put on it instead."
static BLIGHT: CardDef = CardDef {
    name: "Test Blight",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::replacing(&Replacement::counters_put(
            &creature_you_control(),
            Some(CounterKind::MinusOne),
            false,
            Rewrite::Plus(1),
        ))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "{0}: Prevent the next 1 damage that would be dealt to you this turn."
static WARD: CardDef = CardDef {
    name: "Test Damage Ward",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::activated(Cost::NONE).effect(&Effect::PreventDamage {
                to: Recipients::Players(you()),
                prevention: Prevention::Next(1),
                from: None,
                side: PreventSide::To,
                combat_only: false,
            }),
        ],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &INFECT,
    &WITHER,
    &LIFELINK,
    &DEATHTOUCH,
    &BEAR,
    &GIANT,
    &GIDEON,
    &WALKER,
    &BLIGHT,
    &WARD,
]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Infect"),
    (2, "Test Wither"),
    (2, "Test Infect Lifelink"),
    (2, "Test Wither Deathtouch"),
    (2, "Test Bear"),
    (2, "Test Giant"),
    (2, "Test Creature Walker"),
    (2, "Test Walker"),
    (2, "Test Blight"),
    (2, "Test Damage Ward"),
];

fn game() -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.x = Scratch::recording();
    g
}

fn poison(g: &Game, player: Seat) -> u8 {
    g.s.player_counters_of(player, CounterKind::Poison)
}

fn minus_one(g: &Game, slot: Slot) -> u8 {
    g.s.counters_of(slot, CounterKind::MinusOne)
}

/// Refreshes the layer results, as a check does, so a permanent's keywords are read.
fn refresh(g: &mut Game) {
    continuous::layers::refresh(&mut g.s, &g.t, &mut Sink::off()).unwrap();
}

/// Deals `amount` noncombat damage from the object `source` refers to (maybe no longer
/// current) to `to`, and returns how much was dealt.
fn deal(g: &mut Game, source: crate::facade::state::ObjectRef, to: Recipient, amount: u8) -> u8 {
    refresh(g);
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    damage::deal(&mut game, source, to, amount, false).unwrap()
}

fn to_permanent(g: &Game, slot: Slot) -> Recipient {
    Recipient::Permanent(g.s.object_ref(slot))
}

/// Runs the game to its next decision, so the state-based actions are performed.
fn check(g: &mut Game) {
    let _ = next(&mut g.s, &g.t, &mut g.x, &mut Replay);
}

/// Attacks with `attackers` (at the defending player, or at `walker`), has the defender block
/// as `blocks` says, and plays on to the end of combat.
fn attack(g: &mut Game, attackers: &[Slot], walker: Option<Slot>, blocks: &[Slot]) {
    loop {
        let d = g.decide();
        if d.kind == DecisionKind::Attacker {
            break;
        }
        g.choose(Choice(0));
    }
    for &slot in attackers {
        g.pick(Opt::Attack { slot, band: None });
        if g.current().kind == DecisionKind::AttackTarget {
            g.pick(Opt::Defender(walker));
        }
    }
    if g.current().kind == DecisionKind::Attacker {
        g.pick(Opt::Done);
    }
    let mut blocks = blocks.iter();
    while g.s.turn().step() < TurnStep::EndOfCombat {
        let d = match next(&mut g.s, &g.t, &mut g.x, &mut Replay) {
            Step::Decide(d) => d,
            Step::Over(_) => break,
        };
        match d.kind {
            DecisionKind::Blocker => match blocks.next() {
                Some(&blocker) => g.pick(Opt::Block(blocker)),
                None => g.pick(Opt::Done),
            },
            _ => g.choose(Choice(0)),
        }
    }
}

/// Puts `n` counters of `kind` on the permanent in `slot`.
fn put_counters(g: &mut Game, slot: Slot, kind: CounterKind, n: u8) {
    refresh(g);
    with_game(&g.t, &mut g.s, &mut g.x, slot, |game, _| {
        let permanent = game
            .state()
            .permanent(game.state().object_ref(slot))
            .unwrap();
        counters::add(game, permanent, kind, n, true).unwrap();
    });
}

#[test]
fn infect_damage_to_a_player_gives_poison_and_loses_no_life() {
    let mut g = game();
    let attacker = g.give(g.me, INFECT.name, Zone::Battlefield);
    attack(&mut g, &[attacker], None, &[]);
    assert_eq!(poison(&g, g.them), 2);
    assert_eq!(g.s.player(g.them).life(), 20);
}

#[test]
fn infect_damage_with_lifelink_still_gains_life() {
    let mut g = game();
    let attacker = g.give(g.me, LIFELINK.name, Zone::Battlefield);
    attack(&mut g, &[attacker], None, &[]);
    assert_eq!(poison(&g, g.them), 2);
    assert_eq!(g.s.player(g.them).life(), 20);
    assert_eq!(g.s.player(g.me).life(), 22);
}

#[test]
fn wither_damage_to_a_player_is_ordinary_damage() {
    let mut g = game();
    let attacker = g.give(g.me, WITHER.name, Zone::Battlefield);
    attack(&mut g, &[attacker], None, &[]);
    assert_eq!(poison(&g, g.them), 0);
    assert_eq!(g.s.player(g.them).life(), 17);
}

#[test]
fn infect_and_wither_damage_to_a_creature_are_minus_one_counters_and_no_marked_damage() {
    for (name, power) in [(INFECT.name, 2), (WITHER.name, 3)] {
        let mut g = game();
        let source = g.give(g.me, name, Zone::Battlefield);
        let giant = g.give(g.them, GIANT.name, Zone::Battlefield);
        let source = g.s.object_ref(source);
        let to = to_permanent(&g, giant);
        assert_eq!(deal(&mut g, source, to, power), power);
        assert_eq!(minus_one(&g, giant), power, "{name}");
        assert_eq!(g.s.object(giant).damage(), 0, "{name}");
        refresh(&mut g);
        assert_eq!(
            { g.s.derived(giant).toughness },
            5 - i8::try_from(power).unwrap()
        );
    }
}

#[test]
fn a_blocking_creature_dealt_infect_damage_gets_counters_and_no_poison_is_given() {
    let mut g = game();
    let attacker = g.give(g.me, INFECT.name, Zone::Battlefield);
    let giant = g.give(g.them, GIANT.name, Zone::Battlefield);
    attack(&mut g, &[attacker], None, &[giant]);
    assert_eq!(minus_one(&g, giant), 2);
    assert_eq!(poison(&g, g.them), 0);
    // The giant's 5 damage to the 2/2 is ordinary damage.
    assert_eq!(g.s.object(attacker).zone(), Zone::Graveyard);
}

#[test]
fn infect_damage_to_a_planeswalker_removes_loyalty() {
    let mut g = game();
    let attacker = g.give(g.me, INFECT.name, Zone::Battlefield);
    let walker = g.give(g.them, WALKER.name, Zone::Battlefield);
    attack(&mut g, &[attacker], Some(walker), &[]);
    assert_eq!(g.s.object(walker).counters().loyalty, 3);
    assert_eq!(minus_one(&g, walker), 0);
    assert_eq!(poison(&g, g.them), 0);
}

#[test]
fn infect_damage_to_a_creature_planeswalker_removes_loyalty_and_puts_counters() {
    let mut g = game();
    let source = g.give(g.me, INFECT.name, Zone::Battlefield);
    let walker = g.give(g.them, GIDEON.name, Zone::Battlefield);
    let source = g.s.object_ref(source);
    let to = to_permanent(&g, walker);
    deal(&mut g, source, to, 2);
    assert_eq!(g.s.object(walker).counters().loyalty, 3);
    assert_eq!(minus_one(&g, walker), 2);
}

#[test]
fn wither_with_deathtouch_destroys_a_five_five_dealt_one() {
    let mut g = game();
    let source = g.give(g.me, DEATHTOUCH.name, Zone::Battlefield);
    let giant = g.give(g.them, GIANT.name, Zone::Battlefield);
    let source = g.s.object_ref(source);
    let to = to_permanent(&g, giant);
    deal(&mut g, source, to, 1);
    assert_eq!(minus_one(&g, giant), 1);
    check(&mut g);
    assert_eq!(g.s.object(giant).zone(), Zone::Graveyard);
}

#[test]
fn minus_one_counters_stay_through_regeneration_and_cleanup() {
    let mut g = game();
    let source = g.give(g.me, WITHER.name, Zone::Battlefield);
    let giant = g.give(g.them, GIANT.name, Zone::Battlefield);
    let giant_ref = g.s.object_ref(giant);
    let permanent = g.s.permanent(giant_ref).unwrap();
    refresh(&mut g);
    with_game(&g.t, &mut g.s, &mut g.x, giant, |game, resolution| {
        let shield = Continuous::Regeneration(permanent);
        continuous::start(game, resolution, shield, Duration::EndOfTurn).unwrap();
    });
    let source = g.s.object_ref(source);
    deal(&mut g, source, Recipient::Permanent(giant_ref), 3);
    refresh(&mut g);
    with_game(&g.t, &mut g.s, &mut g.x, giant, |game, _| {
        destroy(game, game.state().permanent(giant_ref).unwrap()).unwrap();
    });
    // Regeneration removes the marked damage and taps it (see CR 701.19a), not its counters.
    assert_eq!(g.s.object(giant).zone(), Zone::Battlefield);
    assert!(g.s.object(giant).is_tapped());
    assert_eq!(minus_one(&g, giant), 3);
    // The cleanup step removes marked damage only (see CR 514.2).
    g.s.clear_damage();
    assert_eq!(minus_one(&g, giant), 3);
}

#[test]
fn wither_counters_on_a_creature_with_plus_one_counters_cancel_in_pairs() {
    let mut g = game();
    let source = g.give(g.me, WITHER.name, Zone::Battlefield);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    put_counters(&mut g, bear, CounterKind::PlusOne, 2);
    let source = g.s.object_ref(source);
    let to = to_permanent(&g, bear);
    deal(&mut g, source, to, 3);
    check(&mut g);
    assert_eq!(g.s.object(bear).zone(), Zone::Battlefield);
    assert_eq!(g.s.counters_of(bear, CounterKind::PlusOne), 0);
    assert_eq!(minus_one(&g, bear), 1);
    refresh(&mut g);
    assert_eq!({ g.s.derived(bear).power }, 1);
    assert_eq!({ g.s.derived(bear).toughness }, 1);
}

#[test]
fn an_infect_source_that_left_the_battlefield_uses_its_last_known_information() {
    let mut g = game();
    let source = g.give(g.me, INFECT.name, Zone::Battlefield);
    let giant = g.give(g.them, GIANT.name, Zone::Battlefield);
    refresh(&mut g);
    let gone = g.s.object_ref(source);
    event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        source,
        Zone::Graveyard,
        Reason::Sacrifice,
    )
    .unwrap();
    assert!(!g.s.is_current(gone));
    let to = to_permanent(&g, giant);
    deal(&mut g, gone, to, 2);
    assert_eq!(minus_one(&g, giant), 2);
    assert_eq!(g.s.object(giant).damage(), 0);
}

#[test]
fn prevented_infect_damage_gives_no_poison() {
    let mut g = game();
    let ward = g.give(g.them, WARD.name, Zone::Battlefield);
    let attacker = g.give(g.me, INFECT.name, Zone::Battlefield);
    g.s.board().set_priority(g.them);
    for _ in 0..2 {
        g.pick(Opt::Activate {
            slot: ward,
            ability: ObjectAbility::own(0),
        });
        g.pass_both();
        g.s.board().set_priority(g.them);
    }
    g.s.board().set_priority(g.me);
    attack(&mut g, &[attacker], None, &[]);
    assert_eq!(poison(&g, g.them), 0);
    assert_eq!(g.s.player(g.them).life(), 20);
}

#[test]
fn a_counter_replacement_applies_to_minus_one_counters_from_infect() {
    let mut g = game();
    g.give(g.them, BLIGHT.name, Zone::Battlefield);
    let source = g.give(g.me, INFECT.name, Zone::Battlefield);
    let giant = g.give(g.them, GIANT.name, Zone::Battlefield);
    let source = g.s.object_ref(source);
    let to = to_permanent(&g, giant);
    deal(&mut g, source, to, 2);
    assert_eq!(minus_one(&g, giant), 3);
}

#[test]
fn infect_and_wither_set_the_capabilities_that_read_them() {
    let g = game();
    assert!(g.t.can(Capability::DamageKeywords));
    assert!(g.t.can(Capability::PlayerCounters));
    assert!(g.t.can(Capability::CounterAnnihilation));
}

/// A game whose cards have neither infect nor wither reads neither.
#[test]
fn a_game_without_infect_or_wither_reads_neither() {
    static PLAIN: CardTable = CardTable::new(&[&LAND, &BEAR, &GIANT]);
    let deck: &Decklist = &[(30, "Test Land"), (2, "Test Bear"), (2, "Test Giant")];
    let g = Game::with(&PLAIN, deck, Profile::EXACT);
    assert!(!g.t.can(Capability::DamageKeywords));
    assert!(!g.t.can(Capability::CounterAnnihilation));
}
