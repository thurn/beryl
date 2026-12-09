//! "Doesn't untap during its controller's next untap step" (see CR 502.3): a mark on the
//! permanent that its controller's next untap step reads and clears.

use vellum_card::effect::build::{add_counters, sequence, skip_next_untap, target};
use vellum_card::{Ability, CardDef, Effect, Face, TargetKind, TargetSpec, Types};

use super::LAND;
use super::cast::{Game, cast, object_index};
use crate::facade::filter::Filter;
use crate::facade::ids::{Seat, Slot};
use crate::facade::replacement::event::Sink;
use crate::facade::state::{CounterKind, ObjectMarks, TurnStep, Zone};
use crate::facade::table::Capability;
use crate::facade::zone::Place;
use crate::facade::{CardTable, Choice, DecisionKind, Opt, Profile};

/// A creature with no abilities.
static PLAIN: CardDef = CardDef {
    name: "Test Plain",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

const ANY_CREATURE: &[TargetSpec] = &[TargetSpec::one(
    TargetKind::Permanent,
    Filter::Types(Types::CREATURE),
)];

/// A free instant: "Tap target creature. It doesn't untap during its controller's next untap
/// step."
static FREEZE: CardDef = CardDef {
    name: "Test Freeze",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell().targeting(ANY_CREATURE).effect(&sequence(&[
            Effect::Tap(target()),
            skip_next_untap(target()),
        ]))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free instant: "Target creature doesn't untap during its controller's next untap step."
static HOLD: CardDef = CardDef {
    name: "Test Hold",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(ANY_CREATURE)
            .effect(&skip_next_untap(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free instant: "Put a stun counter on target creature."
static STUN: CardDef = CardDef {
    name: "Test Stun",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(ANY_CREATURE)
            .effect(&add_counters(target(), CounterKind::Stun, 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &PLAIN, &FREEZE, &HOLD, &STUN]);

fn game() -> Game {
    Game::with(
        &CARDS,
        &[
            (12, LAND.name),
            (2, PLAIN.name),
            (2, FREEZE.name),
            (1, HOLD.name),
            (1, STUN.name),
        ],
        Profile::EXACT,
    )
}

/// Casts the free instant `spell` of `player`'s from their library at `at` and resolves it.
fn cast_at(g: &mut Game, player: Seat, spell: &str, at: Slot) {
    let spell = g.give(player, spell, Zone::Hand);
    g.pick(cast(spell));
    loop {
        let d = g.current();
        if d.kind == DecisionKind::Priority {
            break;
        }
        g.choose(object_index(&d, at).unwrap_or(Choice(0)));
    }
    g.pass_both();
}

/// Passes until it is `active`'s turn, in their precombat main phase, with priority and an
/// empty stack.
fn advance(g: &mut Game, active: Seat) {
    loop {
        let d = g.decide();
        if g.s.turn().active() == active
            && g.s.turn().step() == TurnStep::PrecombatMain
            && g.s.stack().is_empty()
            && d.kind == DecisionKind::Priority
        {
            return;
        }
        if d.kind == DecisionKind::Priority {
            g.pick(Opt::Pass);
        } else {
            g.choose(Choice(0));
        }
    }
}

/// Whether the permanent in `slot` is tapped, and whether it still has the mark.
fn state(g: &Game, slot: Slot) -> (bool, bool) {
    (
        g.s.object(slot).is_tapped(),
        g.s.marks(slot).contains(ObjectMarks::SKIPS_NEXT_UNTAP),
    )
}

#[test]
fn a_marked_creature_skips_its_controllers_next_untap_step_and_untaps_in_the_one_after() {
    let mut g = game();
    assert!(g.t.can(Capability::SkipsUntap));
    let (me, them) = (g.me, g.them);
    let creature = g.give(them, PLAIN.name, Zone::Battlefield);
    cast_at(&mut g, me, FREEZE.name, creature);
    assert_eq!(state(&g, creature), (true, true));

    advance(&mut g, them);
    assert_eq!(
        state(&g, creature),
        (true, false),
        "the first untap step skips it"
    );
    advance(&mut g, me);
    advance(&mut g, them);
    assert_eq!(state(&g, creature), (false, false), "the second untaps it");
}

#[test]
fn a_creature_untapped_when_the_step_comes_loses_the_mark_and_untaps_normally_after() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let creature = g.give(them, PLAIN.name, Zone::Battlefield);
    cast_at(&mut g, me, HOLD.name, creature);
    assert_eq!(state(&g, creature), (false, true));

    advance(&mut g, them);
    assert_eq!(
        state(&g, creature),
        (false, false),
        "the step clears the mark"
    );
    g.s.board().set_tapped(creature, true);
    advance(&mut g, me);
    advance(&mut g, them);
    assert_eq!(
        state(&g, creature),
        (false, false),
        "nothing keeps it tapped now"
    );
}

#[test]
fn the_mark_is_read_in_the_untap_step_of_whoever_controls_the_permanent_then() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let creature = g.give(them, PLAIN.name, Zone::Battlefield);
    cast_at(&mut g, me, FREEZE.name, creature);
    g.s.board().set_controller(creature, me);

    advance(&mut g, them);
    assert_eq!(
        state(&g, creature),
        (true, true),
        "its old controller's untap step neither untaps it nor reads the mark"
    );
    advance(&mut g, me);
    assert_eq!(
        state(&g, creature),
        (true, false),
        "its new controller's skips it"
    );
    advance(&mut g, them);
    advance(&mut g, me);
    assert_eq!(state(&g, creature), (false, false));
}

#[test]
fn a_stun_counter_stays_when_the_mark_keeps_the_permanent_tapped() {
    let mut g = game();
    assert!(g.t.can(Capability::Stun));
    let (me, them) = (g.me, g.them);
    let creature = g.give(them, PLAIN.name, Zone::Battlefield);
    cast_at(&mut g, me, STUN.name, creature);
    cast_at(&mut g, me, FREEZE.name, creature);
    let stuns = |g: &Game| g.s.counters_of(creature, CounterKind::Stun);

    // The permanent didn't untap, so no untap was replaced and the counter stays.
    advance(&mut g, them);
    assert_eq!((state(&g, creature), stuns(&g)), ((true, false), 1));
    advance(&mut g, me);
    advance(&mut g, them);
    assert_eq!(
        (state(&g, creature), stuns(&g)),
        ((true, false), 0),
        "the next untap removes the stun counter instead"
    );
    advance(&mut g, me);
    advance(&mut g, them);
    assert_eq!((state(&g, creature), stuns(&g)), ((false, false), 0));
}

#[test]
fn two_such_effects_on_one_permanent_skip_only_one_untap_step() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let creature = g.give(them, PLAIN.name, Zone::Battlefield);
    cast_at(&mut g, me, FREEZE.name, creature);
    cast_at(&mut g, me, FREEZE.name, creature);
    assert_eq!(
        g.s.memos(creature).iter().count(),
        1,
        "one memo holds the mark"
    );

    advance(&mut g, them);
    assert_eq!(state(&g, creature), (true, false));
    advance(&mut g, me);
    advance(&mut g, them);
    assert_eq!(state(&g, creature), (false, false));
}

#[test]
fn a_permanent_that_leaves_and_returns_is_a_new_object_without_the_mark() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let creature = g.give(them, PLAIN.name, Zone::Battlefield);
    cast_at(&mut g, me, FREEZE.name, creature);
    for zone in [Zone::Hand, Zone::Battlefield] {
        g.s.move_object(&mut Sink::off(), creature, zone, Place::Top)
            .unwrap();
    }
    assert!(g.s.marks(creature).is_empty());
    g.s.board().set_tapped(creature, true);

    advance(&mut g, them);
    assert_eq!(state(&g, creature), (false, false));
}

/// The numbers other mechanisms that write the mark rely on: the capability bit and the
/// mark's bit in the memo.
#[test]
fn the_skip_untap_capability_and_mark_keep_their_numbers() {
    assert_eq!(Capability::SkipsUntap as u32, 106);
    assert_eq!(ObjectMarks::SKIPS_NEXT_UNTAP.bits(), 1);
}
