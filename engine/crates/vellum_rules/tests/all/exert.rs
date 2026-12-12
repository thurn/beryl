//! Exert as a creature attacks (see CR 701.43): the active player is asked of each declared
//! attacker with an exert ability whether to exert it; an exerted creature doesn't untap
//! during that player's next untap step, and its linked "when you do" ability triggers.

use vellum_card::effect::build::{
    create_attacking_tokens, each_opponent, modify, sequence, target,
};
use vellum_card::{
    Ability, AbilityIx, Amount, CardDef, Duration, Effect, Face, Keywords, Modification, Players,
    Purpose, Recipients, TargetKind, TargetSpec, Trigger, Types,
};

use super::LAND;
use super::cast::{Game, cast, object_index};
use crate::facade::filter::Filter;
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::{ObjectMarks, TurnStep, Zone};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, Decision, DecisionKind, Opt, Profile};

const THEIR_CREATURE: &[TargetSpec] = &[TargetSpec::one(
    TargetKind::Permanent,
    Filter::All(&[
        Filter::Types(Types::CREATURE),
        Filter::Whose(&Players::EachOpponent),
    ]),
)];

/// A 3/3: "You may exert this creature as it attacks. When you do, it deals 4 damage to target
/// creature an opponent controls."
static EXERTER: CardDef = CardDef {
    name: "Test Exerter",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(3),
        toughness: Some(3),
        abilities: &[
            Ability::exert(Some(AbilityIx::new(1))),
            Ability::triggered(&Trigger::REFLEXIVE)
                .targeting(THEIR_CREATURE)
                .effect(&Effect::DealDamage {
                    to: Recipients::Permanents(target()),
                    amount: Amount::Fixed(4),
                }),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A 2/2 with vigilance and "You may exert this creature as it attacks."
static VIGIL: CardDef = CardDef {
    name: "Test Vigil",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        keywords: Keywords::VIGILANCE,
        abilities: &[Ability::exert(None)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A 0/4 with no abilities, which the exerter's 4 damage kills.
static WALL: CardDef = CardDef {
    name: "Test Wall",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(0),
        toughness: Some(4),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free sorcery: "Gain control of target creature until end of turn. Untap that creature.
/// It gains haste until end of turn."
static STEAL: CardDef = CardDef {
    name: "Test Steal",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::creature()])
            .effect(&sequence(&[
                modify(target(), &[Modification::Control], Duration::EndOfTurn),
                Effect::Untap(target()),
                modify(
                    target(),
                    &[Modification::AddKeywords(Keywords::HASTE)],
                    Duration::EndOfTurn,
                ),
            ]))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A 1/1 token with "You may exert this creature as it attacks."
static EXERT_TOKEN: CardDef = CardDef {
    name: "Test Exert Token",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::exert(None)],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A free instant: "Create a 1/1 token with exert that's tapped and attacking."
static RAISE: CardDef = CardDef {
    name: "Test Raise",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell().effect(&create_attacking_tokens(
            Players::You,
            &EXERT_TOKEN,
            1,
            each_opponent(),
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[&EXERT_TOKEN],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &EXERTER, &VIGIL, &WALL, &STEAL, &RAISE]);

fn game() -> Game {
    let g = Game::with(
        &CARDS,
        &[
            (12, LAND.name),
            (2, EXERTER.name),
            (1, VIGIL.name),
            (2, WALL.name),
            (1, STEAL.name),
            (1, RAISE.name),
        ],
        Profile::EXACT,
    );
    assert!(g.t.can(Capability::AttackChoices) && g.t.can(Capability::SkipsUntap));
    g
}

/// Puts a creature of `player`'s onto the battlefield, ready to attack.
fn creature(g: &mut Game, player: Seat, name: &str) -> Slot {
    g.give(player, name, Zone::Battlefield)
}

/// From the active player's main phase, goes to the declaration of attackers and declares
/// `attackers`, in that order.
fn declare(g: &mut Game, attackers: &[Slot]) {
    g.at(g.s.turn().active(), TurnStep::BeginningOfCombat);
    g.pass_both();
    for &attacker in attackers {
        g.pick(Opt::attack(attacker));
    }
    if g.current().kind == DecisionKind::Attacker {
        g.pick(Opt::Done);
    }
}

/// The open exert question and the attacker it is about, if one is open.
fn exert_question(g: &mut Game) -> Option<(Decision, Slot)> {
    let d = g.current();
    (d.prompt.purpose == Purpose::Exert).then(|| {
        assert_eq!(d.kind, DecisionKind::YesNo);
        let attacker = d.about.sole().expect("the question names its attacker");
        (d, attacker)
    })
}

/// Answers the open exert question about `attacker`.
fn answer(g: &mut Game, attacker: Slot, yes: bool) {
    let (_, asked) = exert_question(g).expect("an exert question");
    assert_eq!(asked, attacker);
    g.pick(if yes { Opt::Yes } else { Opt::No });
}

/// Passes until it is `active`'s turn, in their precombat main phase, with priority and an
/// empty stack, declaring no attackers and no blockers on the way.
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
        match d.kind {
            DecisionKind::Priority => g.pick(Opt::Pass),
            DecisionKind::Attacker | DecisionKind::Blocker => g.pick(Opt::Done),
            _ => g.choose(Choice(0)),
        }
    }
}

/// Whether the permanent in `slot` is tapped, and who exerted it if its mark is still there.
fn state(g: &Game, slot: Slot) -> (bool, Option<Seat>) {
    (g.s.object(slot).is_tapped(), g.s.marks(slot).exerter())
}

#[test]
fn an_exerted_attacker_taps_is_marked_and_its_trigger_resolves_before_blockers() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let exerter = creature(&mut g, me, EXERTER.name);
    let wall = creature(&mut g, them, WALL.name);
    declare(&mut g, &[exerter]);
    answer(&mut g, exerter, true);
    assert_eq!(state(&g, exerter), (true, Some(me)));
    // An instant in each hand makes each priority a real choice, so no pass is skipped. The
    // wall is the trigger's one legal target, chosen without asking. The trigger resolves
    // before the defending player is asked for blockers.
    g.give(me, RAISE.name, Zone::Hand);
    g.give(them, RAISE.name, Zone::Hand);
    while g.s.object(wall).zone() == Zone::Battlefield {
        let d = g.current();
        assert_ne!(d.kind, DecisionKind::Blocker, "the trigger resolves first");
        match d.kind {
            DecisionKind::Priority => g.pick(Opt::Pass),
            _ => g.choose(object_index(&d, wall).unwrap_or(Choice(0))),
        }
    }
    assert_eq!(g.s.object(wall).zone(), Zone::Graveyard);
    assert_eq!(g.s.turn().step(), TurnStep::DeclareAttackers);
}

#[test]
fn an_attacker_not_exerted_has_no_mark_and_no_trigger() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let exerter = creature(&mut g, me, EXERTER.name);
    let wall = creature(&mut g, them, WALL.name);
    declare(&mut g, &[exerter]);
    answer(&mut g, exerter, false);
    assert_eq!(state(&g, exerter), (true, None));
    assert!(g.s.stack().is_empty());
    assert_eq!(g.current().kind, DecisionKind::Priority);
    assert_eq!(g.s.object(wall).zone(), Zone::Battlefield);
}

#[test]
fn a_creature_is_exerted_without_a_legal_target_and_its_trigger_is_removed() {
    let mut g = game();
    let me = g.me;
    let exerter = creature(&mut g, me, EXERTER.name);
    declare(&mut g, &[exerter]);
    answer(&mut g, exerter, true);
    assert_eq!(state(&g, exerter), (true, Some(me)));
    assert!(g.s.stack().is_empty());
    assert_eq!(g.current().kind, DecisionKind::Priority);
}

#[test]
fn an_exerted_creature_stays_tapped_through_its_controllers_next_untap_step() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let exerter = creature(&mut g, me, EXERTER.name);
    declare(&mut g, &[exerter]);
    answer(&mut g, exerter, true);
    advance(&mut g, them);
    assert_eq!(
        state(&g, exerter),
        (true, Some(me)),
        "the opponent's untap step neither untaps it nor reads the mark"
    );
    advance(&mut g, me);
    assert_eq!(
        state(&g, exerter),
        (true, None),
        "its controller's skips it"
    );
    advance(&mut g, them);
    advance(&mut g, me);
    assert_eq!(state(&g, exerter), (false, None), "the one after untaps it");
}

#[test]
fn an_exerted_creature_already_untapped_loses_the_mark_in_the_untap_step() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let vigil = creature(&mut g, me, VIGIL.name);
    declare(&mut g, &[vigil]);
    answer(&mut g, vigil, true);
    assert_eq!(
        state(&g, vigil),
        (false, Some(me)),
        "vigilance keeps it untapped"
    );
    advance(&mut g, them);
    advance(&mut g, me);
    assert_eq!(state(&g, vigil), (false, None));
    g.s.board().set_tapped(vigil, true);
    advance(&mut g, them);
    advance(&mut g, me);
    assert_eq!(
        state(&g, vigil),
        (false, None),
        "nothing keeps it tapped now"
    );
}

#[test]
fn a_creature_exerted_by_a_player_who_controls_it_until_end_of_turn_untaps_for_its_owner() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let exerter = creature(&mut g, them, EXERTER.name);
    let steal = g.give(me, STEAL.name, Zone::Hand);
    g.pick(cast(steal));
    let d = g.current();
    if d.kind == DecisionKind::Target {
        g.choose(object_index(&d, exerter).expect("their creature is a target"));
    }
    g.pass_both();
    assert_eq!(g.s.controller(exerter), me);
    declare(&mut g, &[exerter]);
    assert_eq!(
        state(&g, exerter),
        (true, None),
        "it taps as it attacks, before the question"
    );
    answer(&mut g, exerter, true);
    assert_eq!(state(&g, exerter), (true, Some(me)));
    advance(&mut g, them);
    assert_eq!(g.s.controller(exerter), them);
    assert_eq!(
        state(&g, exerter),
        (false, Some(me)),
        "its owner's untap step is not the next untap step of the player who exerted it"
    );
    advance(&mut g, me);
    assert_eq!(
        state(&g, exerter),
        (false, None),
        "that player's untap step clears it"
    );
}

#[test]
fn two_exert_creatures_are_asked_in_battlefield_order() {
    let mut g = game();
    let me = g.me;
    let vigil = creature(&mut g, me, VIGIL.name);
    let exerter = creature(&mut g, me, EXERTER.name);
    let first =
        g.s.battlefield()
            .iter()
            .copied()
            .find(|&slot| slot == vigil || slot == exerter);
    let first = first.expect("both are on the battlefield");
    let second = if first == vigil { exerter } else { vigil };
    declare(&mut g, &[exerter, vigil]);
    answer(&mut g, first, false);
    answer(&mut g, second, true);
    assert_eq!(g.s.marks(first).exerter(), None);
    assert_eq!(g.s.marks(second).exerter(), Some(me));
}

#[test]
fn a_creature_put_onto_the_battlefield_attacking_is_not_asked() {
    let mut g = game();
    let me = g.me;
    let exerter = creature(&mut g, me, EXERTER.name);
    declare(&mut g, &[exerter]);
    answer(&mut g, exerter, false);
    let raise = g.give(me, RAISE.name, Zone::Hand);
    g.pick(cast(raise));
    g.pass_both();
    assert!(exert_question(&mut g).is_none());
    let token = (g.s.battlefield().iter().copied())
        .find(|&slot| g.s.definition_name(&g.t, slot) == EXERT_TOKEN.name)
        .expect("the token entered");
    assert!(g.s.object(token).is_attacking());
    assert!(g.s.marks(token).is_empty());
}

/// Exert's mark keeps its bit, and the seat of the player who exerted it above that bit.
#[test]
fn the_exert_mark_keeps_its_bit_and_its_seat() {
    assert_eq!(ObjectMarks::EXERTED.bits(), 1 << 4);
    assert_eq!(ObjectMarks::exerted_by(Seat::P1).exerter(), Some(Seat::P1));
    assert_eq!(ObjectMarks::SKIPS_NEXT_UNTAP.exerter(), None);
}
