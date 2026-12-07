//! Hexproof (CR 702.11b), which only an opponent's spells and abilities respect, and stun
//! counters (CR 122.1d), each of which keeps its permanent tapped through one untap.

use beryl_card::effect::build::{add_counters, modify, put_onto_battlefield, target};
use beryl_card::{
    Ability, CardDef, Cost, Duration, Effect, Face, Keywords, Modification, ObjectAbility, Objects,
    PutOnto, TargetKind, TargetSpec, Types,
};

use super::LAND;
use super::cast::{Game, REMOVAL, cast, index_of, object_index};
use crate::facade::filter::Filter;
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::{CounterKind, TurnStep, Zone};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, DecisionKind, Opt, Profile};

/// A creature with hexproof.
static HEXED: CardDef = CardDef {
    name: "Test Hexed",
    shape: beryl_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        keywords: Keywords::HEXPROOF,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A creature with no abilities.
static PLAIN: CardDef = CardDef {
    name: "Test Plain",
    shape: beryl_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A creature that can give itself hexproof until end of turn.
static WARDED: CardDef = CardDef {
    name: "Test Warded",
    shape: beryl_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::activated(Cost::NONE).effect(&modify(
            Objects::This,
            &[Modification::AddKeywords(Keywords::HEXPROOF)],
            Duration::EndOfTurn,
        ))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

const ANY_CREATURE: &[TargetSpec] = &[TargetSpec::one(
    TargetKind::Permanent,
    Filter::Types(Types::CREATURE),
)];

/// A free instant: "Put two stun counters on target creature."
static STUNNER: CardDef = CardDef {
    name: "Test Stunner",
    shape: beryl_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(ANY_CREATURE)
            .effect(&add_counters(target(), CounterKind::Stun, 2))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free instant: "Untap target creature."
static UNTAPPER: CardDef = CardDef {
    name: "Test Untapper",
    shape: beryl_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(ANY_CREATURE)
            .effect(&Effect::Untap(target()))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static HEXPROOF_CARDS: CardTable = CardTable::new(&[&LAND, &REMOVAL, &HEXED, &PLAIN, &WARDED]);

static STUN_CARDS: CardTable = CardTable::new(&[&LAND, &PLAIN, &STUNNER, &UNTAPPER]);

fn hexproof_game() -> Game {
    Game::with(
        &HEXPROOF_CARDS,
        &[
            (14, LAND.name),
            (2, REMOVAL.name),
            (2, HEXED.name),
            (2, PLAIN.name),
            (1, WARDED.name),
        ],
        Profile::EXACT,
    )
}

fn stun_game() -> Game {
    Game::with(
        &STUN_CARDS,
        &[
            (16, LAND.name),
            (2, PLAIN.name),
            (1, STUNNER.name),
            (1, UNTAPPER.name),
        ],
        Profile::EXACT,
    )
}

/// The objects the open decision offers.
fn offered(g: &mut Game) -> Vec<Slot> {
    let d = g.current();
    (0..d.len())
        .filter_map(|i| d.candidates.object(Choice(i as u16)))
        .collect()
}

/// Casts `spell` with `at` as its target, answering every other decision with its first
/// option, and stops once the spell is on the stack and its caster has priority.
fn cast_at(g: &mut Game, spell: Slot, at: Slot) {
    g.pick(cast(spell));
    loop {
        let d = g.current();
        if d.kind == DecisionKind::Priority {
            return;
        }
        g.choose(object_index(&d, at).unwrap_or(Choice(0)));
    }
}

/// Passes until it is `active`'s turn, in `step`, with priority and an empty stack.
fn advance(g: &mut Game, active: Seat, step: TurnStep) {
    loop {
        let d = g.decide();
        if g.s.turn().active() == active
            && g.s.turn().step() == step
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

#[test]
fn only_an_opponent_of_its_controller_cannot_target_a_permanent_with_hexproof() {
    let mut g = hexproof_game();
    assert!(g.t.can(Capability::Hexproof));
    g.give(g.me, LAND.name, Zone::Battlefield);
    g.give(g.me, LAND.name, Zone::Battlefield);
    let removal = g.give(g.me, REMOVAL.name, Zone::Hand);
    let theirs = g.give(g.them, HEXED.name, Zone::Battlefield);

    // Their creature with hexproof is the only creature: the spell has no legal target.
    assert!(!g.offers_cast(removal));

    let mine = g.give(g.me, HEXED.name, Zone::Battlefield);
    let plain = g.give(g.them, PLAIN.name, Zone::Battlefield);
    g.pick(cast(removal));
    let offered = offered(&mut g);
    assert!(offered.contains(&mine), "its controller can target it");
    assert!(offered.contains(&plain));
    assert!(!offered.contains(&theirs), "an opponent cannot target it");
}

#[test]
fn hexproof_gained_in_response_counters_the_spell_and_ends_with_the_turn() {
    let mut g = hexproof_game();
    for _ in 0..4 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    let first = g.give(g.me, REMOVAL.name, Zone::Hand);
    let warded = g.give(g.them, WARDED.name, Zone::Battlefield);

    cast_at(&mut g, first, warded);
    let d = g.current();
    g.choose(index_of(&d, Opt::Pass).unwrap());
    g.pick(Opt::Activate {
        slot: warded,
        ability: ObjectAbility::own(0),
    });
    g.pass_both();
    assert!(g.s.keywords(&g.t, warded).contains(Keywords::HEXPROOF));
    g.pass_both();
    // The target became illegal, so the spell did nothing (see CR 608.2b).
    assert_eq!(g.s.object(first).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(warded).zone(), Zone::Battlefield);

    let second = g.give(g.me, REMOVAL.name, Zone::Hand);
    assert!(!g.offers_cast(second), "hexproof lasts until the turn ends");

    let (me, them) = (g.me, g.them);
    advance(&mut g, them, TurnStep::PrecombatMain);
    assert!(!g.s.keywords(&g.t, warded).contains(Keywords::HEXPROOF));
    advance(&mut g, me, TurnStep::PrecombatMain);
    cast_at(&mut g, second, warded);
    g.pass_both();
    assert_eq!(g.s.object(warded).zone(), Zone::Graveyard);
}

#[test]
fn two_stun_counters_keep_a_permanent_tapped_through_two_untap_steps() {
    let mut g = stun_game();
    assert!(g.t.can(Capability::Stun));
    let stunner = g.give(g.me, STUNNER.name, Zone::Hand);
    let creature = g.give(g.them, PLAIN.name, Zone::Battlefield);
    g.s.board().set_tapped(creature, true);

    cast_at(&mut g, stunner, creature);
    g.pass_both();
    assert_eq!(g.s.counters_of(creature, CounterKind::Stun), 2);

    let stuns = |g: &Game| {
        (
            g.s.object(creature).is_tapped(),
            g.s.counters_of(creature, CounterKind::Stun),
        )
    };
    let (me, them) = (g.me, g.them);
    advance(&mut g, them, TurnStep::PrecombatMain);
    assert_eq!(
        stuns(&g),
        (true, 1),
        "the first untap step removes a counter"
    );
    advance(&mut g, me, TurnStep::PrecombatMain);
    advance(&mut g, them, TurnStep::PrecombatMain);
    assert_eq!(stuns(&g), (true, 0), "the second removes the last");
    advance(&mut g, me, TurnStep::PrecombatMain);
    advance(&mut g, them, TurnStep::PrecombatMain);
    assert_eq!(stuns(&g), (false, 0), "the third untaps it");
}

#[test]
fn an_effect_that_would_untap_a_stunned_permanent_removes_a_counter_instead() {
    let mut g = stun_game();
    let stunner = g.give(g.me, STUNNER.name, Zone::Hand);
    let untapper = g.give(g.me, UNTAPPER.name, Zone::Hand);
    let creature = g.give(g.me, PLAIN.name, Zone::Battlefield);
    g.s.board().set_tapped(creature, true);
    cast_at(&mut g, stunner, creature);
    g.pass_both();

    cast_at(&mut g, untapper, creature);
    g.pass_both();
    assert!(g.s.object(creature).is_tapped());
    assert_eq!(g.s.counters_of(creature, CounterKind::Stun), 1);
}

#[test]
fn an_untapped_permanent_keeps_its_stun_counters_when_an_effect_would_untap_it() {
    let mut g = stun_game();
    let stunner = g.give(g.me, STUNNER.name, Zone::Hand);
    let untapper = g.give(g.me, UNTAPPER.name, Zone::Hand);
    let creature = g.give(g.me, PLAIN.name, Zone::Battlefield);
    cast_at(&mut g, stunner, creature);
    g.pass_both();

    // Only a tapped permanent would become untapped (see CR 701.26b), so nothing is replaced.
    cast_at(&mut g, untapper, creature);
    g.pass_both();
    assert!(!g.s.object(creature).is_tapped());
    assert_eq!(g.s.counters_of(creature, CounterKind::Stun), 2);
}

/// A free sorcery that puts itself onto the battlefield with a stun counter, the way a
/// reanimation spell returns a creature "with a stun counter on it".
static STUNNED_ARRIVAL: CardDef = CardDef {
    name: "Test Stunned Arrival",
    shape: beryl_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&put_onto_battlefield(&PutOnto {
            objects: Objects::This,
            under: None,
            tapped: false,
            linked: false,
            attacking: None,
            counters: Some((CounterKind::Stun, 1)),
        }))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static ARRIVAL_CARDS: CardTable = CardTable::new(&[&LAND, &STUNNED_ARRIVAL]);

/// A permanent that arrives with a stun counter needs the stun rules as much as one that is
/// given the counter later: without the capability its untap step would ignore the counter.
#[test]
fn putting_a_permanent_onto_the_battlefield_with_a_stun_counter_enables_stun() {
    let g = Game::with(
        &ARRIVAL_CARDS,
        &[(19, LAND.name), (1, STUNNED_ARRIVAL.name)],
        Profile::EXACT,
    );
    assert!(g.t.can(Capability::Stun));
}

static DEATHTOUCH_ARRIVAL: CardDef = CardDef {
    name: "Test Deathtouch Arrival",
    shape: beryl_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&put_onto_battlefield(&PutOnto {
            objects: Objects::This,
            under: None,
            tapped: false,
            linked: false,
            attacking: None,
            counters: Some((CounterKind::Deathtouch, 1)),
        }))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static KEYWORD_ARRIVAL_CARDS: CardTable = CardTable::new(&[&LAND, &DEATHTOUCH_ARRIVAL]);

/// A permanent put onto the battlefield with a keyword counter enables keyword-counter layers
/// and the keyword's own capability through the same walk as `Effect::AddCounters`.
#[test]
fn putting_a_permanent_onto_the_battlefield_with_a_keyword_counter_enables_its_capabilities() {
    let g = Game::with(
        &KEYWORD_ARRIVAL_CARDS,
        &[(19, LAND.name), (1, DEATHTOUCH_ARRIVAL.name)],
        Profile::EXACT,
    );
    assert!(g.t.can(Capability::KeywordCounters));
    assert!(g.t.can(Capability::LayerInputs));
    assert!(g.t.can(Capability::Deathtouch));
}
