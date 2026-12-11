//! Evolve, mentor and renown, the keywords that grow a creature with +1/+1 counters, and the
//! cost "remove N counters from this", each shown with test cards: when each triggers, what
//! its condition or target reads as it resolves, and when the cost can be paid.

use vellum_card::{
    Ability, AbilityIx, Cost, CostPart, CounterKind, Face, Keywords, ObjectAbility, Types,
};
use vellum_kernel::memos::ObjectMarks;

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::card::CardDef;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{self, Reason};
use crate::facade::state::Zone;
use crate::facade::zones::counters;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile, TurnStep};

/// A free creature card of the test pool, with its abilities.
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
                has_mana_cost: true,
                ..Face::EMPTY
            }],
        )
    };
}

/// A 2/2 with evolve.
static EVOLVER: CardDef = creature!("Test Evolver", 2, 2, Keywords::NONE, &[Ability::evolve()]);
/// A 2/2 with two instances of evolve.
static TWICE: CardDef = creature!(
    "Test Twice Evolver",
    2,
    2,
    Keywords::NONE,
    &[Ability::evolve(), Ability::evolve()]
);
/// A 3/3 with mentor.
static MENTOR: CardDef = creature!("Test Mentor", 3, 3, Keywords::NONE, &[Ability::mentor()]);
/// A 1/1 with vigilance and renown 1, so it can attack in two combats in a row.
static RENOWNED: CardDef = creature!(
    "Test Renowned",
    1,
    1,
    Keywords::VIGILANCE,
    &[Ability::renown(1)]
);

static REMOVE_TWO: [CostPart; 1] = [CostPart::remove_n(CounterKind::PlusOne, 2)];
/// A 1/1 with "Remove two +1/+1 counters from this creature: Draw a card."
static SPENDER: CardDef =
    creature!(
        "Test Spender",
        1,
        1,
        Keywords::NONE,
        &[Ability::activated(Cost::of_parts(&REMOVE_TWO)).effect(
            &vellum_card::effect::build::draw(vellum_card::effect::build::you(), 1)
        )]
    );

static BEAR: CardDef = creature!("Test Bear", 2, 2, Keywords::NONE, &[]);
/// Greater than a 2/2 in power only.
static BRUTE: CardDef = creature!("Test Brute", 3, 1, Keywords::NONE, &[]);
/// Greater than a 2/2 in toughness only.
static WALL: CardDef = creature!("Test Wall", 1, 3, Keywords::NONE, &[]);
static GIANT: CardDef = creature!("Test Giant", 3, 3, Keywords::NONE, &[]);
static WALKER: CardDef = vellum_card::definition::card(
    "Test Walker",
    &[Face::EMPTY.types(Types::PLANESWALKER).loyalty(4)],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND, &EVOLVER, &TWICE, &MENTOR, &RENOWNED, &SPENDER, &BEAR, &BRUTE, &WALL, &GIANT, &WALKER,
]);

const DECK: &Decklist = &[
    (30, LAND.name),
    (2, EVOLVER.name),
    (1, TWICE.name),
    (1, MENTOR.name),
    (1, RENOWNED.name),
    (1, SPENDER.name),
    (4, BEAR.name),
    (2, BRUTE.name),
    (2, WALL.name),
    (2, GIANT.name),
    (1, WALKER.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn mine(g: &mut Game, name: &str) -> Slot {
    g.give(g.me, name, Zone::Battlefield)
}

fn plus_ones(g: &Game, slot: Slot) -> u32 {
    g.s.counters_of(slot, CounterKind::PlusOne).into()
}

/// Casts the card named `name` from the starting player's hand and lets the spell resolve,
/// leaving any trigger on the stack. Returns the permanent.
fn enter(g: &mut Game, name: &str) -> Slot {
    let slot = g.give(g.me, name, Zone::Hand);
    g.pick(cast(slot));
    g.pass_both();
    slot
}

/// Both players pass until the stack is empty, and the triggers of one controller are put on
/// it in the order first offered.
fn resolve_all(g: &mut Game) {
    while !g.s.stack().is_empty() || !g.s.triggers().is_empty() {
        if g.current().kind == DecisionKind::Priority {
            g.pass_both();
        } else {
            g.choose(Choice(0));
        }
    }
}

/// Puts `n` +1/+1 counters on the permanent in `slot`, as an effect does.
fn grow(g: &mut Game, slot: Slot, n: u8) {
    let permanent = g.s.permanent(g.s.object_ref(slot)).unwrap();
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    counters::add(&mut game, permanent, CounterKind::PlusOne, n, true).unwrap();
}

/// Plays the starting player's combat from its beginning: `attackers` attack the other
/// player, or `at` where it is given, and every other question takes its first answer. Stops
/// with priority in the declare attackers step once every attack trigger is on the stack.
fn declare(g: &mut Game, attackers: &[Slot], at: Option<Slot>) {
    g.at(g.me, TurnStep::BeginningOfCombat);
    let mut attacking = attackers.iter();
    loop {
        // The open decision, without passing a priority the player would only pass: their
        // own trigger alone on the stack is passed silently by `decide`.
        let d = g.current();
        match d.kind {
            DecisionKind::Attacker => match attacking.next() {
                Some(&slot) => g.pick(Opt::Attack { slot, band: None }),
                None => g.pick(Opt::Done),
            },
            DecisionKind::AttackTarget => g.pick(Opt::Defender(at)),
            DecisionKind::Priority if g.s.turn().step() == TurnStep::DeclareAttackers => return,
            _ => g.choose(Choice(0)),
        }
    }
}

/// Plays on from [`declare`] to the postcombat main phase with every trigger resolved.
fn finish_combat(g: &mut Game) {
    loop {
        let d = g.decide();
        if g.s.turn().step() == TurnStep::PostcombatMain
            && g.s.stack().is_empty()
            && g.s.triggers().is_empty()
        {
            return;
        }
        match d.kind {
            DecisionKind::Blocker => g.pick(Opt::Done),
            _ => g.choose(Choice(0)),
        }
    }
}

#[test]
fn evolve_triggers_for_greater_power_alone_and_for_greater_toughness_alone() {
    let mut g = game();
    let evolver = mine(&mut g, EVOLVER.name);
    enter(&mut g, BRUTE.name);
    assert_eq!(g.s.stack().len(), 1, "a 3/1 is greater in power");
    resolve_all(&mut g);
    assert_eq!(plus_ones(&g, evolver), 1);

    let mut g = game();
    let evolver = mine(&mut g, EVOLVER.name);
    enter(&mut g, WALL.name);
    assert_eq!(g.s.stack().len(), 1, "a 1/3 is greater in toughness");
    resolve_all(&mut g);
    assert_eq!(plus_ones(&g, evolver), 1);
}

#[test]
fn evolve_does_not_trigger_for_a_creature_no_greater_in_either() {
    let mut g = game();
    let evolver = mine(&mut g, EVOLVER.name);
    enter(&mut g, BEAR.name);
    assert!(g.s.stack().is_empty(), "equal power and toughness");
    assert!(g.s.triggers().is_empty());
    assert_eq!(plus_ones(&g, evolver), 0);
}

#[test]
fn evolve_does_not_trigger_for_the_evolving_creature_itself() {
    let mut g = game();
    let evolver = enter(&mut g, EVOLVER.name);
    assert!(g.s.stack().is_empty());
    assert_eq!(plus_ones(&g, evolver), 0);
}

#[test]
fn evolve_uses_the_last_known_size_of_a_creature_that_left() {
    let mut g = game();
    let evolver = mine(&mut g, EVOLVER.name);
    let giant = enter(&mut g, GIANT.name);
    assert_eq!(g.s.stack().len(), 1);
    // It is destroyed before the trigger resolves.
    event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        giant,
        Zone::Graveyard,
        Reason::Destroy,
    )
    .unwrap();
    resolve_all(&mut g);
    assert_eq!(g.s.object(giant).zone(), Zone::Graveyard);
    assert_eq!(plus_ones(&g, evolver), 1, "the 3/3 as it last existed");
}

#[test]
fn evolve_does_nothing_if_the_creature_grew_before_it_resolves() {
    let mut g = game();
    let evolver = mine(&mut g, EVOLVER.name);
    enter(&mut g, GIANT.name);
    assert_eq!(g.s.stack().len(), 1);
    // A 4/4 now: the 3/3 is no longer greater, so the intervening "if" fails (CR 603.4).
    grow(&mut g, evolver, 2);
    resolve_all(&mut g);
    assert_eq!(plus_ones(&g, evolver), 2);
}

#[test]
fn two_instances_of_evolve_trigger_separately() {
    let mut g = game();
    let twice = mine(&mut g, TWICE.name);
    enter(&mut g, GIANT.name);
    assert_eq!(
        g.s.stack().len() + g.s.triggers().len(),
        2,
        "each instance triggers (CR 702.100d)"
    );
    resolve_all(&mut g);
    // The first makes it a 3/3, so the second finds the 3/3 no greater and does nothing.
    assert_eq!(plus_ones(&g, twice), 1);
}

#[test]
fn mentor_puts_a_counter_on_an_attacker_with_lesser_power() {
    let mut g = game();
    let mentor = mine(&mut g, MENTOR.name);
    let bear = mine(&mut g, BEAR.name);
    declare(&mut g, &[mentor, bear], None);
    assert_eq!(g.s.stack().len(), 1);
    resolve_all(&mut g);
    assert_eq!(plus_ones(&g, bear), 1);
    assert_eq!(plus_ones(&g, mentor), 0);
}

#[test]
fn mentor_does_nothing_if_its_target_grew_to_equal_power() {
    let mut g = game();
    let mentor = mine(&mut g, MENTOR.name);
    let bear = mine(&mut g, BEAR.name);
    declare(&mut g, &[mentor, bear], None);
    assert_eq!(g.s.stack().len(), 1);
    // A 3/3 now, no longer of lesser power: the target is illegal as it resolves.
    grow(&mut g, bear, 1);
    resolve_all(&mut g);
    assert_eq!(plus_ones(&g, bear), 1, "only the counter the test put");
}

#[test]
fn mentor_cannot_target_itself() {
    let mut g = game();
    let mentor = mine(&mut g, MENTOR.name);
    declare(&mut g, &[mentor], None);
    assert!(
        g.s.stack().is_empty(),
        "no legal target, so nothing is put on the stack"
    );
    finish_combat(&mut g);
    assert_eq!(plus_ones(&g, mentor), 0);
}

#[test]
fn renown_triggers_once_and_the_creature_becomes_renowned() {
    let mut g = game();
    let renowned = mine(&mut g, RENOWNED.name);
    declare(&mut g, &[renowned], None);
    finish_combat(&mut g);
    assert_eq!(plus_ones(&g, renowned), 1);
    assert!(g.s.marks(renowned).contains(ObjectMarks::RENOWNED));
    // A second combat's damage does not trigger it: it is renowned (CR 603.4).
    declare(&mut g, &[renowned], None);
    finish_combat(&mut g);
    assert_eq!(plus_ones(&g, renowned), 1);
}

#[test]
fn a_renowned_creature_that_leaves_and_returns_is_not_renowned() {
    let mut g = game();
    let renowned = mine(&mut g, RENOWNED.name);
    declare(&mut g, &[renowned], None);
    finish_combat(&mut g);
    assert!(g.s.marks(renowned).contains(ObjectMarks::RENOWNED));
    for zone in [Zone::Exile, Zone::Battlefield] {
        event::move_one(
            &mut g.s,
            &g.t,
            &mut g.x.events,
            renowned,
            zone,
            Reason::Effect,
        )
        .unwrap();
    }
    g.s.board().set_sick(renowned, false);
    assert!(!g.s.marks(renowned).contains(ObjectMarks::RENOWNED));
    declare(&mut g, &[renowned], None);
    finish_combat(&mut g);
    assert_eq!(plus_ones(&g, renowned), 1, "a new object, renowned again");
}

#[test]
fn renown_does_not_trigger_on_combat_damage_to_a_planeswalker() {
    let mut g = game();
    let renowned = mine(&mut g, RENOWNED.name);
    let walker = g.give(g.them, WALKER.name, Zone::Battlefield);
    declare(&mut g, &[renowned], Some(walker));
    finish_combat(&mut g);
    assert_eq!(plus_ones(&g, renowned), 0);
    assert!(!g.s.marks(renowned).contains(ObjectMarks::RENOWNED));
}

/// Whether the open priority decision offers the spender's ability.
fn offers_spending(g: &mut Game, spender: Slot) -> bool {
    let d = g.current();
    super::cast::index_of(
        &d,
        Opt::Activate {
            slot: spender,
            ability: ObjectAbility::Own(AbilityIx::new(0)),
        },
    )
    .is_some()
}

#[test]
fn removing_two_counters_needs_two_counters_and_removes_both() {
    let mut g = game();
    let spender = mine(&mut g, SPENDER.name);
    g.s.board()
        .set_counters(spender, CounterKind::PlusOne, 1)
        .unwrap();
    assert!(
        !offers_spending(&mut g, spender),
        "one counter cannot pay (CR 118.3)"
    );

    g.s.board()
        .set_counters(spender, CounterKind::PlusOne, 3)
        .unwrap();
    assert!(offers_spending(&mut g, spender));
    g.pick(Opt::Activate {
        slot: spender,
        ability: ObjectAbility::Own(AbilityIx::new(0)),
    });
    assert_eq!(plus_ones(&g, spender), 1, "two removed as the cost is paid");
}
