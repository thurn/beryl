//! Poison counters: the ten-poison loss (see CR 704.5c) and toxic (see CR 702.164), with
//! test-only cards.
//!
//! Implements: none. Exercises the poison state-based action and toxic's combat damage.

use vellum_card::effect::build::{permanents, you};
use vellum_card::phrases::creature_you_control;
use vellum_card::{
    Ability, CardDef, Cost, CounterKind, Effect, Face, GrantIx, Keywords, LayerSpec, Modification,
    ObjectAbility, PreventSide, Prevention, Recipients, Types,
};

use super::{LAND, cast::Game};
use crate::facade::combat::damage;
use crate::facade::decision::{DecisionKind, Outcome};
use crate::facade::ids::{Seat, Slot};
use crate::facade::next;
use crate::facade::replacement::event::{Event, LossCause, Recipient};
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, Decklist, Opt, Profile, Replay, Scratch, Step, TurnStep};

const POISON: CounterKind = CounterKind::Poison;

const fn creature(power: i8, keywords: Keywords, abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::CREATURE,
        power: Some(power),
        toughness: Some(2),
        keywords,
        abilities,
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

static TOXIC_ONE: CardDef = card(
    "Test Toxic One",
    &creature(2, Keywords::NONE, &[Ability::toxic(1)]),
);
static TOXIC_TWO: CardDef = card(
    "Test Toxic Two",
    &creature(2, Keywords::NONE, &[Ability::toxic(2)]),
);
static DOUBLE: CardDef = card(
    "Test Toxic Double Striker",
    &creature(2, Keywords::DOUBLE_STRIKE, &[Ability::toxic(1)]),
);
static BEAR: CardDef = card("Test Bear", &creature(2, Keywords::NONE, &[]));

/// "Creatures you control have toxic 1."
static GRANTER: CardDef = CardDef {
    name: "Test Toxic Granter",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: permanents(creature_you_control()),
            condition: None,
            modifications: &[Modification::Grant(GrantIx::new(0))],
        })],
        grants: &[Ability::toxic(1)],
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

static CARDS: CardTable = CardTable::new(&[
    &LAND, &TOXIC_ONE, &TOXIC_TWO, &DOUBLE, &BEAR, &GRANTER, &WARD, &WALKER,
]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Toxic One"),
    (2, "Test Toxic Two"),
    (2, "Test Toxic Double Striker"),
    (2, "Test Bear"),
    (2, "Test Toxic Granter"),
    (2, "Test Damage Ward"),
    (2, "Test Walker"),
];

fn game() -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.x = Scratch::recording();
    g
}

fn poison(g: &Game, player: Seat) -> u8 {
    g.s.player_counters_of(player, POISON)
}

/// Runs the game to its next decision or its end, returning the end's outcome.
fn run(g: &mut Game) -> Option<Outcome> {
    match next(&mut g.s, &g.t, &mut g.x, &mut Replay) {
        Step::Decide(_) => None,
        Step::Over(o) => Some(o),
    }
}

/// The cause the last loss event gave for `player`.
fn cause(g: &Game, player: Seat) -> Option<LossCause> {
    g.x.events.events().iter().rev().find_map(|e| match *e {
        Event::Lose { player: p, cause } if p == player => Some(cause),
        _ => None,
    })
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

/// Sets `player`'s poison counters to `count`.
fn give_poison(g: &mut Game, player: Seat, count: u8) {
    g.s.add_player_counters(player, POISON, count).unwrap();
}

#[test]
fn ten_poison_counters_lose_the_game_and_nine_do_not() {
    let mut g = game();
    {
        let who = g.them;
        give_poison(&mut g, who, 9);
    }
    assert_eq!(run(&mut g), None);
    {
        let who = g.them;
        give_poison(&mut g, who, 1);
    }
    assert_eq!(run(&mut g), Some(Outcome::Win(g.me)));
    assert_eq!(cause(&g, g.them), Some(LossCause::Poison));
}

#[test]
fn both_players_reaching_ten_at_once_is_a_draw() {
    let mut g = game();
    {
        let who = g.me;
        give_poison(&mut g, who, 10);
    }
    {
        let who = g.them;
        give_poison(&mut g, who, 12);
    }
    assert_eq!(run(&mut g), Some(Outcome::Draw));
    assert_eq!(cause(&g, g.me), Some(LossCause::Poison));
    assert_eq!(cause(&g, g.them), Some(LossCause::Poison));
}

#[test]
fn no_life_and_ten_poison_at_once_names_life() {
    let mut g = game();
    {
        let who = g.them;
        give_poison(&mut g, who, 10);
    }
    g.s.board().set_life(g.them, 0);
    assert_eq!(run(&mut g), Some(Outcome::Win(g.me)));
    assert_eq!(cause(&g, g.them), Some(LossCause::Life));
}

#[test]
fn an_unblocked_toxic_creature_gives_poison_besides_its_damage() {
    let mut g = game();
    let attacker = g.give(g.me, TOXIC_ONE.name, Zone::Battlefield);
    attack(&mut g, &[attacker], None, &[]);
    assert_eq!(poison(&g, g.them), 1);
    assert_eq!(g.s.player(g.them).life(), 18);
}

#[test]
fn toxic_values_on_one_creature_add_up() {
    let mut g = game();
    g.give(g.me, GRANTER.name, Zone::Battlefield);
    let attacker = g.give(g.me, TOXIC_TWO.name, Zone::Battlefield);
    attack(&mut g, &[attacker], None, &[]);
    assert_eq!(poison(&g, g.them), 3);
}

#[test]
fn a_blocked_toxic_creature_gives_no_poison() {
    let mut g = game();
    let attacker = g.give(g.me, TOXIC_ONE.name, Zone::Battlefield);
    let blocker = g.give(g.them, BEAR.name, Zone::Battlefield);
    attack(&mut g, &[attacker], None, &[blocker]);
    assert_eq!(poison(&g, g.them), 0);
}

#[test]
fn toxic_damage_to_a_planeswalker_gives_no_poison() {
    let mut g = game();
    let attacker = g.give(g.me, TOXIC_ONE.name, Zone::Battlefield);
    let walker = g.give(g.them, WALKER.name, Zone::Battlefield);
    attack(&mut g, &[attacker], Some(walker), &[]);
    assert_eq!(g.s.object(walker).counters().loyalty, 3);
    assert_eq!(poison(&g, g.them), 0);
}

#[test]
fn noncombat_damage_from_a_toxic_creature_gives_no_poison() {
    let mut g = game();
    let source = g.give(g.me, TOXIC_ONE.name, Zone::Battlefield);
    crate::facade::continuous::layers::refresh(
        &mut g.s,
        &g.t,
        &mut crate::facade::replacement::event::Sink::off(),
    )
    .unwrap();
    let source = g.s.object_ref(source);
    let mut deal = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    let to = Recipient::Player(g.them);
    assert_eq!(damage::deal(&mut deal, source, to, 2, false).unwrap(), 2);
    assert_eq!(poison(&g, g.them), 0);
}

#[test]
fn damage_prevented_in_part_still_gives_all_of_toxic_and_prevented_in_full_none() {
    for (shields, dealt, poisoned) in [(1, 1, 2), (2, 0, 0)] {
        let mut g = game();
        let ward = g.give(g.them, WARD.name, Zone::Battlefield);
        let attacker = g.give(g.me, TOXIC_TWO.name, Zone::Battlefield);
        // The defender shields themselves in the attacker's main phase.
        g.s.board().set_priority(g.them);
        for _ in 0..shields {
            g.pick(Opt::Activate {
                slot: ward,
                ability: ObjectAbility::own(0),
            });
            g.pass_both();
            g.s.board().set_priority(g.them);
        }
        g.s.board().set_priority(g.me);
        attack(&mut g, &[attacker], None, &[]);
        assert_eq!(g.s.player(g.them).life(), 20 - dealt, "{shields} shields");
        assert_eq!(poison(&g, g.them), poisoned, "{shields} shields");
    }
}

#[test]
fn a_double_striker_with_toxic_gives_poison_with_each_strike() {
    let mut g = game();
    let attacker = g.give(g.me, DOUBLE.name, Zone::Battlefield);
    attack(&mut g, &[attacker], None, &[]);
    assert_eq!(poison(&g, g.them), 2);
    assert_eq!(g.s.player(g.them).life(), 16);
}

#[test]
fn toxic_gives_the_tenth_counter_and_the_next_check_ends_the_game() {
    let mut g = game();
    {
        let who = g.them;
        give_poison(&mut g, who, 9);
    }
    let attacker = g.give(g.me, TOXIC_ONE.name, Zone::Battlefield);
    attack(&mut g, &[attacker], None, &[]);
    assert_eq!(g.s.outcome(), Some(Outcome::Win(g.me)));
    assert_eq!(cause(&g, g.them), Some(LossCause::Poison));
}

#[test]
fn a_toxic_card_sets_the_capabilities_that_read_it() {
    let g = game();
    assert!(g.t.can(crate::facade::table::Capability::DamageKeywords));
    assert!(g.t.can(crate::facade::table::Capability::PlayerCounters));
}
