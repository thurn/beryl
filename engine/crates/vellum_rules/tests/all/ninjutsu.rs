//! Ninjutsu (CR 702.49) with test-only cards: activated from the hand once blockers are
//! declared, returning an unblocked attacker, and putting the card onto the battlefield tapped
//! and attacking what that attacker attacked.

use vellum_card::effect::build::{gain_life, you};

use super::LAND;
use super::cast::{Game, index_of, object_index};
use crate::facade::card::{
    Ability, CardDef, Face, ManaCost, ObjectAbility, Purpose, Trigger, Types,
};
use crate::facade::ids::Slot;
use crate::facade::state::{AttackTarget, Tracker, TurnStep, Zone, ZoneKey};
use crate::facade::table::Capability;
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile};

/// "Ninjutsu {1}. Whenever this creature attacks, you gain 1 life. Whenever this creature
/// deals combat damage to a player, you gain 10 life."
static NINJA: CardDef = CardDef {
    name: "Test Ninja",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::new(3, [0, 0, 0, 0, 0, 0]),
        types: Types::CREATURE,
        power: Some(3),
        toughness: Some(3),
        abilities: &[
            Ability::ninjutsu(ManaCost::new(1, [0, 0, 0, 0, 0, 0])),
            Ability::triggered(&Trigger::ATTACKS).effect(&gain_life(you(), 1)),
            Ability::triggered(&Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER)
                .effect(&gain_life(you(), 10)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A noncreature artifact with ninjutsu {1}.
static RELIC: CardDef = CardDef {
    name: "Test Relic",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::new(2, [0, 0, 0, 0, 0, 0]),
        types: Types::ARTIFACT,
        abilities: &[Ability::ninjutsu(ManaCost::new(1, [0, 0, 0, 0, 0, 0]))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static BEAR: CardDef = CardDef {
    name: "Test Bear",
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

/// A creature unlike [`BEAR`], so the two are not one option.
static OX: CardDef = CardDef {
    name: "Test Ox",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(3),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static WALKER: CardDef = CardDef {
    name: "Test Walker",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::PLANESWALKER,
        loyalty: Some(5),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &NINJA, &RELIC, &BEAR, &OX, &WALKER]);
const DECK: &Decklist = &[
    (24, LAND.name),
    (4, NINJA.name),
    (4, RELIC.name),
    (6, BEAR.name),
    (2, OX.name),
    (2, WALKER.name),
];

/// A game at the attacker's beginning of combat, with two lands to pay ninjutsu.
fn game() -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for _ in 0..2 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    g.at(g.me, TurnStep::BeginningOfCombat);
    g
}

/// Ninjutsu, the first ability of a card in hand.
fn ninjutsu(slot: Slot) -> Opt {
    Opt::Activate {
        slot,
        ability: ObjectAbility::own(0),
    }
}

/// Plays on to the first priority decision in `step`, declaring `attacks` (each attacker
/// and the planeswalker it attacks, if any) and `blocks` (each blocker and its attacker).
fn play_to(
    g: &mut Game,
    step: TurnStep,
    attacks: &[(Slot, Option<Slot>)],
    blocks: &[(Slot, Slot)],
) {
    let (mut attacked, mut blocked) = (0, 0);
    loop {
        let d = g.current();
        match d.kind {
            DecisionKind::Priority if g.s.turn().step() == step => return,
            DecisionKind::Priority => g.choose(index_of(&d, Opt::Pass).expect("a pass")),
            DecisionKind::Attacker => match attacks.get(attacked) {
                Some(&(slot, _)) => g.pick(Opt::attack(slot)),
                None => g.pick(Opt::Done),
            },
            DecisionKind::AttackTarget => {
                g.pick(Opt::Defender(attacks[attacked].1));
                attacked += 1;
            }
            DecisionKind::Blocker => match blocks.get(blocked) {
                Some(&(defender, _)) => g.pick(Opt::Block(defender)),
                None => g.pick(Opt::Done),
            },
            DecisionKind::BlockTarget => {
                g.pick_object(blocks[blocked].1);
                blocked += 1;
            }
            _ => panic!("unexpected {d:?}"),
        }
        // An attacker with nothing to choose but the player is declared without a target
        // decision.
        if d.kind == DecisionKind::Attacker
            && attacked < attacks.len()
            && g.current().kind != DecisionKind::AttackTarget
            && g.s.object(attacks[attacked].0).is_attacking()
        {
            attacked += 1;
        }
        if d.kind == DecisionKind::Blocker
            && blocked < blocks.len()
            && g.current().kind != DecisionKind::BlockTarget
            && g.s.object(blocks[blocked].0).is_blocking()
        {
            blocked += 1;
        }
    }
}

/// Activates ninjutsu of `ninja`, returning `returned`, and resolves it.
fn sneak_in(g: &mut Game, ninja: Slot, returned: Slot) {
    g.pick(ninjutsu(ninja));
    let d = g.current();
    if d.kind == DecisionKind::ChooseObject {
        assert_eq!(d.prompt.purpose, Purpose::ReturnToHandCost);
        g.pick_object(returned);
    }
    // The mana, if it is asked.
    while g.current().kind != DecisionKind::Priority {
        let d = g.current();
        g.choose(crate::facade::Choice(0));
        assert_ne!(d.kind, DecisionKind::ChooseObject, "{d:?}");
    }
    assert_eq!(g.s.object(returned).zone(), Zone::Hand);
    g.pass_both();
}

#[test]
fn a_game_with_ninjutsu_has_its_capability() {
    let g = game();
    assert!(g.t.can(Capability::Ninjutsu));
}

#[test]
fn ninjutsu_returns_an_unblocked_attacker_and_enters_tapped_and_attacking_its_player() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let bear = g.give(me, BEAR.name, Zone::Battlefield);
    let ninja = g.give(me, NINJA.name, Zone::Hand);
    play_to(&mut g, TurnStep::DeclareBlockers, &[(bear, None)], &[]);
    sneak_in(&mut g, ninja, bear);
    let o = g.s.object(ninja);
    assert_eq!(o.zone(), Zone::Battlefield);
    assert!(o.is_tapped());
    assert_eq!(o.attack_target(), Some(AttackTarget::Player(them)));
    assert!(!o.is_blocked());
    assert!(g.s.zone(ZoneKey::Of(me, Zone::Hand)).contains(bear));
    // It was never declared as an attacker (see CR 508.4): its attack trigger did not
    // trigger, and it did not attack this turn.
    assert_eq!(g.s.player(me).life(), 20);
    assert!(!g.s.tracked(Tracker::AttackedThisTurn, ninja));
    // It deals combat damage.
    play_to(&mut g, TurnStep::PostcombatMain, &[], &[]);
    assert_eq!(g.s.player(them).life(), 17);
    assert_eq!(g.s.player(me).life(), 30);
}

#[test]
fn the_ninja_attacks_the_planeswalker_the_returned_creature_attacked() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let walker = g.give(them, WALKER.name, Zone::Battlefield);
    let bear = g.give(me, BEAR.name, Zone::Battlefield);
    let ninja = g.give(me, NINJA.name, Zone::Hand);
    play_to(
        &mut g,
        TurnStep::DeclareBlockers,
        &[(bear, Some(walker))],
        &[],
    );
    assert_eq!(
        g.s.object(bear).attack_target(),
        Some(AttackTarget::Planeswalker(walker))
    );
    sneak_in(&mut g, ninja, bear);
    assert_eq!(
        g.s.object(ninja).attack_target(),
        Some(AttackTarget::Planeswalker(walker))
    );
    play_to(&mut g, TurnStep::PostcombatMain, &[], &[]);
    assert_eq!(g.s.player(them).life(), 20);
    let loyalty =
        g.s.counters_of(walker, crate::facade::state::CounterKind::Loyalty);
    assert_eq!(vellum_kernel::Number::to_i64(loyalty), 2);
}

#[test]
fn the_ninja_enters_out_of_combat_once_that_planeswalker_has_left() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let walker = g.give(them, WALKER.name, Zone::Battlefield);
    let bear = g.give(me, BEAR.name, Zone::Battlefield);
    let ninja = g.give(me, NINJA.name, Zone::Hand);
    play_to(
        &mut g,
        TurnStep::DeclareBlockers,
        &[(bear, Some(walker))],
        &[],
    );
    g.pick(ninjutsu(ninja));
    while g.current().kind != DecisionKind::Priority {
        g.choose(crate::facade::Choice(0));
    }
    // The planeswalker leaves while the ability is on the stack (see CR 508.4a).
    crate::facade::replacement::event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        walker,
        Zone::Graveyard,
        crate::facade::replacement::event::Reason::Effect,
    )
    .unwrap();
    g.pass_both();
    let o = g.s.object(ninja);
    assert_eq!(o.zone(), Zone::Battlefield);
    assert!(o.is_tapped());
    assert!(!o.is_attacking());
}

#[test]
fn ninjutsu_is_not_offered_before_blockers_nor_with_only_blocked_attackers() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let bear = g.give(me, BEAR.name, Zone::Battlefield);
    let blocker = g.give(them, BEAR.name, Zone::Battlefield);
    let ninja = g.give(me, NINJA.name, Zone::Hand);
    assert!(index_of(&g.current(), ninjutsu(ninja)).is_none());
    play_to(&mut g, TurnStep::DeclareAttackers, &[(bear, None)], &[]);
    assert!(g.s.object(bear).is_attacking());
    assert!(index_of(&g.current(), ninjutsu(ninja)).is_none());
    play_to(&mut g, TurnStep::DeclareBlockers, &[], &[(blocker, bear)]);
    assert!(g.s.object(bear).is_blocked());
    assert!(index_of(&g.current(), ninjutsu(ninja)).is_none());
}

#[test]
fn the_returned_creature_is_chosen_among_the_unblocked_attackers() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let bear = g.give(me, BEAR.name, Zone::Battlefield);
    let ox = g.give(me, OX.name, Zone::Battlefield);
    let other_ninja = g.give(me, NINJA.name, Zone::Battlefield);
    let blocker = g.give(them, BEAR.name, Zone::Battlefield);
    let ninja = g.give(me, NINJA.name, Zone::Hand);
    let attacks = [(bear, None), (ox, None), (other_ninja, None)];
    play_to(
        &mut g,
        TurnStep::DeclareBlockers,
        &attacks,
        &[(blocker, bear)],
    );
    assert!(g.s.object(bear).is_blocked());
    g.pick(ninjutsu(ninja));
    let d = g.current();
    assert_eq!(d.prompt.purpose, Purpose::ReturnToHandCost);
    assert!(object_index(&d, bear).is_none());
    assert!(object_index(&d, ox).is_some());
    assert!(object_index(&d, other_ninja).is_some());
}

#[test]
fn a_noncreature_permanent_with_ninjutsu_enters_tapped_and_out_of_combat() {
    let mut g = game();
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    let relic = g.give(g.me, RELIC.name, Zone::Hand);
    play_to(&mut g, TurnStep::DeclareBlockers, &[(bear, None)], &[]);
    sneak_in(&mut g, relic, bear);
    let o = g.s.object(relic);
    assert_eq!(o.zone(), Zone::Battlefield);
    assert!(o.is_tapped());
    assert!(!o.is_attacking());
}
