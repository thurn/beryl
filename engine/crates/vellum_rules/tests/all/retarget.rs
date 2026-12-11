//! Changing the targets of a spell or ability on the stack ([`StackEffect::ChangeTargets`],
//! CR 115.7), in each of its three forms: "change the target of" (every target must change),
//! "you may choose new targets for" (each target may be kept), and "change the target of ... to
//! [object]" (one target changes to a given object).

use vellum_card::effect::build::{deal_divided, destroy, gain_life, sequence, target};
use vellum_card::{
    Ability, CardDef, Cost, CostPart, Effect, Face, Filter, Keywords, ObjectAbility, Objects, Part,
    Players, Purpose, SpecIx, StackEffect, TargetChange, TargetKind, TargetSpec, Types,
};

use super::LAND;
use super::cast::{Game, cast, index_of, object_index};
use crate::facade::ids::{Seat, Slot};
use crate::facade::layout::Queue as _;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, DecisionKind, Opt, Profile};

const fn card(name: &'static str, face: &'static Face) -> CardDef {
    CardDef {
        name,
        shape: vellum_card::definition::Shape::Single,
        faces: std::slice::from_ref(face),
        tokens: &[],
    }
}

const ANY_CREATURE: TargetSpec =
    TargetSpec::one(TargetKind::Permanent, Filter::Types(Types::CREATURE));

const fn instant(abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::INSTANT,
        abilities,
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

/// "Change the target of target spell with a single target."
static REDIRECT: CardDef = card(
    "Test Redirect",
    &instant(&[Ability::spell()
        .target(&TargetSpec::spell().with_a_single_target())
        .effect(&Effect::OnStack(StackEffect::ChangeTargets {
            of: target(),
            how: TargetChange::ChangeTheTarget,
        }))]),
);

/// "You may choose new targets for target spell."
static SWERVE: CardDef = card(
    "Test Swerve",
    &instant(&[Ability::spell()
        .target(&TargetSpec::spell())
        .effect(&Effect::OnStack(StackEffect::ChangeTargets {
            of: target(),
            how: TargetChange::ChooseNew,
        }))]),
);

/// An artifact creature: "{0}: Change the target of target spell or ability to this creature."
static SKITE: CardDef = card(
    "Test Skite",
    &Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        power: Some(0),
        toughness: Some(4),
        abilities: &[Ability::activated(Cost::NONE)
            .target(&TargetSpec::spell_or_ability())
            .effect(&Effect::OnStack(StackEffect::ChangeTargets {
                of: target(),
                how: TargetChange::ChangeOneTo(Objects::This),
            }))],
        has_mana_cost: true,
        ..Face::EMPTY
    },
);

const CREATURE: Face = Face {
    types: Types::CREATURE,
    power: Some(1),
    toughness: Some(5),
    has_mana_cost: true,
    ..Face::EMPTY
};

// Distinct cards, since the engine offers one of several identical objects as one choice.
static ONE: CardDef = card("Test Retarget One", &CREATURE);
static TWO: CardDef = card("Test Retarget Two", &CREATURE);
static THREE: CardDef = card("Test Retarget Three", &CREATURE);

static SHROUDED: CardDef = card(
    "Test Retarget Hexproof",
    &Face {
        keywords: Keywords::HEXPROOF,
        ..CREATURE
    },
);

/// "Ward—Pay 3 life."
static WARDED: CardDef = card(
    "Test Retarget Ward",
    &Face {
        abilities: &[Ability::ward(Cost::part(&CostPart::Life(3)))],
        ..CREATURE
    },
);

/// "Destroy target creature."
static KILL: CardDef = card(
    "Test Retarget Kill",
    &instant(&[Ability::spell()
        .target(&ANY_CREATURE)
        .effect(&destroy(target()))]),
);

/// "Destroy two target creatures."
static DOUBLE_KILL: CardDef = card(
    "Test Retarget Double Kill",
    &instant(&[Ability::spell()
        .target(&TargetSpec {
            count: 2,
            ..ANY_CREATURE
        })
        .effect(&destroy(target()))]),
);

/// "Tap target creature. Untap target creature." Two separate targets that may be the same
/// creature.
static TAP_UNTAP: CardDef = card(
    "Test Retarget Tap Untap",
    &instant(&[Ability::spell()
        .targeting(&[ANY_CREATURE, ANY_CREATURE])
        .effect(&sequence(&[
            Effect::Tap(Objects::Target(SpecIx::new(0))),
            Effect::Untap(Objects::Target(SpecIx::new(1))),
        ]))]),
);

/// "Deal 4 damage divided as you choose among one, two, three or four target creatures."
static DIVIDE: CardDef = card(
    "Test Retarget Divide",
    &instant(&[Ability::spell()
        .target(&TargetSpec::creature().range(1, 4))
        .effect(&deal_divided(4))]),
);

/// "Counter target spell."
static NEGATE: CardDef = card(
    "Test Retarget Negate",
    &instant(&[Ability::spell()
        .target(&TargetSpec::spell())
        .effect(&vellum_card::effect::build::counter(target()))]),
);

/// "You gain 1 life."
static FILLER: CardDef = card(
    "Test Retarget Filler",
    &instant(&[Ability::spell().effect(&gain_life(Players::You, 1))]),
);

/// An artifact: "{0}: Tap target creature."
static TAPPER: CardDef = card(
    "Test Retarget Tapper",
    &Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::activated(Cost::NONE)
            .target(&ANY_CREATURE)
            .effect(&Effect::Tap(Objects::Target(SpecIx::new(0))))],
        has_mana_cost: true,
        ..Face::EMPTY
    },
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &REDIRECT,
    &SWERVE,
    &SKITE,
    &ONE,
    &TWO,
    &THREE,
    &SHROUDED,
    &WARDED,
    &KILL,
    &DOUBLE_KILL,
    &TAP_UNTAP,
    &DIVIDE,
    &NEGATE,
    &FILLER,
    &TAPPER,
]);

fn game() -> Game {
    let mut g = Game::with(
        &CARDS,
        &[
            (10, LAND.name),
            (1, REDIRECT.name),
            (1, SWERVE.name),
            (1, SKITE.name),
            (1, ONE.name),
            (1, TWO.name),
            (1, THREE.name),
            (1, SHROUDED.name),
            (1, WARDED.name),
            (2, KILL.name),
            (1, DOUBLE_KILL.name),
            (1, TAP_UNTAP.name),
            (1, DIVIDE.name),
            (1, NEGATE.name),
            (1, FILLER.name),
            (1, TAPPER.name),
        ],
        Profile::EXACT,
    );
    let me = g.me;
    g.main(me);
    g
}

/// Answers the open decision with the option that names each of `at` in turn, or with its
/// first option, until a player has priority.
fn aim(g: &mut Game, at: &[Slot]) {
    let mut left = at.to_vec();
    loop {
        let d = g.current();
        if d.kind == DecisionKind::Priority {
            return;
        }
        let offered = |slot| object_index(&d, slot).or_else(|| index_of(&d, Opt::Object(slot)));
        let pick = left.iter().position(|&slot| offered(slot).is_some());
        let choice = pick.map_or(Choice(0), |i| offered(left.remove(i)).unwrap());
        g.choose(choice);
    }
}

fn cast_at(g: &mut Game, spell: Slot, at: &[Slot]) {
    g.pick(cast(spell));
    aim(g, at);
}

/// Puts a `def` onto the battlefield under `player`'s control, and brings the continuous
/// effects up to date so that the next spell cast sees it.
fn creature(g: &mut Game, player: Seat, def: &CardDef) -> Slot {
    let slot = g.give(player, def.name, Zone::Battlefield);
    g.current();
    slot
}

/// The player with priority passes it, without passing for the next player too.
fn pass(g: &mut Game) {
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::Priority, "{d:?}");
    g.choose(index_of(&d, Opt::Pass).unwrap());
}

/// Whether the open decision offers object `slot`.
fn offers(d: &crate::facade::Decision, slot: Slot) -> bool {
    object_index(d, slot).is_some() || index_of(d, Opt::Object(slot)).is_some()
}

fn zone(g: &Game, slot: Slot) -> Zone {
    g.s.object(slot).zone()
}

/// The objects the stack entry at `place` (from the bottom) targets, in order.
fn targets(g: &Game, place: usize) -> Vec<Option<Slot>> {
    g.s.stack()[place]
        .targets
        .as_slice()
        .iter()
        .map(|t| t.as_object().map(|r| r.slot))
        .collect()
}

/// The open decision, which must be a forced change of a target: no option keeps it.
fn forced_change(g: &mut Game, kept: Slot) -> crate::facade::Decision {
    let d = g.current();
    assert_eq!(d.prompt.purpose, Purpose::ChangeTarget, "{d:?}");
    assert!(!offers(&d, kept), "the old target is not offered");
    d
}

#[test]
fn change_the_target_moves_a_kill_to_the_creature_its_controller_names() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let first = creature(&mut g, them, &ONE);
    let second = creature(&mut g, them, &TWO);
    let third = creature(&mut g, them, &THREE);
    let kill = g.give(me, KILL.name, Zone::Hand);
    let redirect = g.give(them, REDIRECT.name, Zone::Hand);
    cast_at(&mut g, kill, &[first]);
    pass(&mut g);
    cast_at(&mut g, redirect, &[kill]);
    g.pass_both();
    let d = forced_change(&mut g, first);
    assert_eq!(d.player, them, "the redirecting spell's controller chooses");
    assert!(offers(&d, second) && offers(&d, third));
    aim(&mut g, &[second]);
    assert_eq!(targets(&g, 0), [Some(second)]);
    g.pass_both();
    assert_eq!(zone(&g, second), Zone::Graveyard);
    assert_eq!(zone(&g, first), Zone::Battlefield);
}

#[test]
fn change_the_target_with_no_other_legal_target_leaves_it_unchanged() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let only = creature(&mut g, them, &ONE);
    let kill = g.give(me, KILL.name, Zone::Hand);
    let redirect = g.give(me, REDIRECT.name, Zone::Hand);
    cast_at(&mut g, kill, &[only]);
    cast_at(&mut g, redirect, &[kill]);
    g.pass_both();
    assert_eq!(g.current().kind, DecisionKind::Priority, "nothing is asked");
    assert_eq!(targets(&g, 0), [Some(only)]);
}

#[test]
fn a_spell_with_two_targets_has_no_single_target() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let first = creature(&mut g, them, &ONE);
    let second = creature(&mut g, them, &TWO);
    let double = g.give(me, DOUBLE_KILL.name, Zone::Hand);
    let redirect = g.give(me, REDIRECT.name, Zone::Hand);
    cast_at(&mut g, double, &[first, second]);
    assert!(!g.offers_cast(redirect), "two targets");

    // One creature chosen for two instances of the word "target" is two targets.
    let mut g = game();
    let first = creature(&mut g, them, &THREE);
    let both = g.give(me, TAP_UNTAP.name, Zone::Hand);
    let redirect = g.give(me, REDIRECT.name, Zone::Hand);
    cast_at(&mut g, both, &[first, first]);
    assert_eq!(targets(&g, 0), [Some(first), Some(first)]);
    assert!(!g.offers_cast(redirect), "the same creature twice");
}

#[test]
fn a_counterspell_can_change_to_a_spell_above_it_or_the_redirector_never_itself() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let victim = creature(&mut g, them, &ONE);
    let kill = g.give(me, KILL.name, Zone::Hand);
    let negate = g.give(them, NEGATE.name, Zone::Hand);
    let filler = g.give(me, FILLER.name, Zone::Hand);
    let redirect = g.give(me, REDIRECT.name, Zone::Hand);
    cast_at(&mut g, kill, &[victim]);
    pass(&mut g);
    cast_at(&mut g, negate, &[kill]);
    cast_at(&mut g, filler, &[]);
    cast_at(&mut g, redirect, &[negate]);
    g.pass_both();
    let d = forced_change(&mut g, kill);
    assert!(offers(&d, filler), "a spell above it");
    assert!(offers(&d, redirect), "the resolving spell");
    assert!(!offers(&d, negate), "never itself");
    aim(&mut g, &[redirect]);
    // The counterspell's new target has left the stack, so it does nothing.
    let negate_at = g.s.spell_stack_position(negate).unwrap();
    assert_eq!(targets(&g, negate_at), [Some(redirect)]);
    g.pass_both(); // the filler
    g.pass_both(); // the counterspell, whose target is gone
    assert_eq!(zone(&g, negate), Zone::Graveyard);
    g.pass_both();
    assert_eq!(zone(&g, victim), Zone::Graveyard, "the kill resolved");
}

#[test]
fn choose_new_targets_can_keep_an_illegal_target_and_change_another() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let first = creature(&mut g, them, &ONE);
    let second = creature(&mut g, them, &TWO);
    let third = creature(&mut g, them, &THREE);
    let both = g.give(me, TAP_UNTAP.name, Zone::Hand);
    let swerve = g.give(me, SWERVE.name, Zone::Hand);
    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, both, &[first, second]);
    cast_at(&mut g, swerve, &[both]);
    cast_at(&mut g, kill, &[first]);
    g.pass_both();
    assert_eq!(zone(&g, first), Zone::Graveyard);
    g.pass_both();
    // The first target, now illegal, is offered to be kept as the first option.
    let d = g.current();
    assert_eq!(d.prompt.purpose, Purpose::Retarget);
    assert_eq!(d.prompt.part, Part::Pick);
    assert_eq!(index_of(&d, Opt::Object(first)), Some(Choice(0)));
    g.choose(Choice(0));
    let d = g.current();
    assert_eq!(index_of(&d, Opt::Object(second)), Some(Choice(0)));
    aim(&mut g, &[third]);
    assert_eq!(targets(&g, 0), [Some(first), Some(third)]);
}

#[test]
fn a_new_target_may_not_repeat_another_target_of_the_same_word() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let first = creature(&mut g, them, &ONE);
    let second = creature(&mut g, them, &TWO);
    let third = creature(&mut g, them, &THREE);
    let double = g.give(me, DOUBLE_KILL.name, Zone::Hand);
    let swerve = g.give(me, SWERVE.name, Zone::Hand);
    cast_at(&mut g, double, &[first, second]);
    cast_at(&mut g, swerve, &[double]);
    g.pass_both();
    let d = g.current();
    assert_eq!(d.prompt.purpose, Purpose::Retarget);
    assert!(!offers(&d, second), "already a target of the word");
    assert!(offers(&d, third));
}

#[test]
fn a_divided_amount_stays_with_its_target_when_the_target_changes() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let first = creature(&mut g, them, &ONE);
    let second = creature(&mut g, them, &TWO);
    let third = creature(&mut g, them, &THREE);
    let divide = g.give(me, DIVIDE.name, Zone::Hand);
    let swerve = g.give(me, SWERVE.name, Zone::Hand);
    g.pick(cast(divide));
    g.pick(Opt::Number(2));
    // Divides with the first offered split.
    aim(&mut g, &[first, second]);
    let at = [first, second];
    assert_eq!(targets(&g, 0), at.map(Some));
    cast_at(&mut g, swerve, &[divide]);
    g.pass_both();
    g.choose(Choice(0)); // keeps the first target
    aim(&mut g, &[third]);
    g.pass_both();
    let damage = [first, second, third].map(|slot| g.s.object(slot).damage());
    // The second creature's share went to the third, and the first kept its own.
    assert_eq!(damage[1], 0, "{damage:?}");
    assert_eq!(damage[0] + damage[2], 4, "{damage:?}");
    assert!(damage[0] > 0 && damage[2] > 0, "{damage:?}");
}

#[test]
fn a_spell_redirected_to_a_ward_creature_triggers_ward_its_controller_pays() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let plain = creature(&mut g, them, &ONE);
    let warded = creature(&mut g, them, &WARDED);
    let kill = g.give(me, KILL.name, Zone::Hand);
    let redirect = g.give(them, REDIRECT.name, Zone::Hand);
    cast_at(&mut g, kill, &[plain]);
    pass(&mut g);
    cast_at(&mut g, redirect, &[kill]);
    g.pass_both();
    aim(&mut g, &[warded]);
    assert_eq!(g.s.stack().len(), 2, "the kill and the ward trigger");
    g.pass_both();
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::YesNo, "{d:?}");
    assert_eq!(d.prompt.purpose, Purpose::UnlessPaysLife);
    assert_eq!(d.player, me, "the kill's controller pays");
    g.pick(Opt::No);
    assert_eq!(zone(&g, kill), Zone::Graveyard, "countered");
    assert_eq!(zone(&g, warded), Zone::Battlefield);
}

#[test]
fn hexproof_is_read_from_the_changed_spells_controller() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let plain = creature(&mut g, them, &ONE);
    let theirs = creature(&mut g, them, &SHROUDED);
    let mine = creature(&mut g, me, &SHROUDED);
    let other = creature(&mut g, them, &TWO);
    let kill = g.give(me, KILL.name, Zone::Hand);
    let redirect = g.give(them, REDIRECT.name, Zone::Hand);
    cast_at(&mut g, kill, &[plain]);
    pass(&mut g);
    cast_at(&mut g, redirect, &[kill]);
    g.pass_both();
    let d = forced_change(&mut g, plain);
    assert!(
        !offers(&d, theirs),
        "hexproof against the kill's controller"
    );
    assert!(offers(&d, mine));
    assert!(offers(&d, other));
}

#[test]
fn change_one_to_moves_the_target_to_the_named_object() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let plain = creature(&mut g, them, &ONE);
    let skite = creature(&mut g, them, &SKITE);
    let kill = g.give(me, KILL.name, Zone::Hand);
    cast_at(&mut g, kill, &[plain]);
    pass(&mut g);
    g.pick(Opt::Activate {
        slot: skite,
        ability: ObjectAbility::own(0),
    });
    aim(&mut g, &[kill]);
    g.pass_both();
    assert_eq!(targets(&g, 0), [Some(skite)]);
}

#[test]
fn change_one_to_does_nothing_when_the_object_is_not_a_legal_target() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let skite = creature(&mut g, them, &SKITE);
    let filler = g.give(me, FILLER.name, Zone::Hand);
    let negate = g.give(me, NEGATE.name, Zone::Hand);
    cast_at(&mut g, filler, &[]);
    cast_at(&mut g, negate, &[filler]);
    pass(&mut g);
    g.pick(Opt::Activate {
        slot: skite,
        ability: ObjectAbility::own(0),
    });
    aim(&mut g, &[negate]);
    g.pass_both();
    assert_eq!(g.current().kind, DecisionKind::Priority);
    assert_eq!(targets(&g, 1), [Some(filler)], "a creature is not a spell");
}

#[test]
fn change_one_to_asks_which_target_when_several_could_change() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let first = creature(&mut g, them, &ONE);
    let second = creature(&mut g, them, &TWO);
    let skite = creature(&mut g, them, &SKITE);
    let double = g.give(me, DOUBLE_KILL.name, Zone::Hand);
    cast_at(&mut g, double, &[first, second]);
    pass(&mut g);
    g.pick(Opt::Activate {
        slot: skite,
        ability: ObjectAbility::own(0),
    });
    aim(&mut g, &[double]);
    g.pass_both();
    let d = g.current();
    assert_eq!(d.prompt.purpose, Purpose::ChangeTarget);
    assert_eq!(d.player, them);
    assert!(offers(&d, first) && offers(&d, second));
    aim(&mut g, &[second]);
    assert_eq!(targets(&g, 0), [Some(first), Some(skite)]);
}

#[test]
fn an_ability_can_be_retargeted() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let plain = creature(&mut g, them, &ONE);
    let skite = creature(&mut g, them, &SKITE);
    let tapper = g.give(me, TAPPER.name, Zone::Battlefield);
    g.pick(Opt::Activate {
        slot: tapper,
        ability: ObjectAbility::own(0),
    });
    aim(&mut g, &[plain]);
    pass(&mut g);
    g.pick(Opt::Activate {
        slot: skite,
        ability: ObjectAbility::own(0),
    });
    aim(&mut g, &[]);
    g.pass_both();
    assert_eq!(targets(&g, 0), [Some(skite)]);
    g.pass_both();
    assert!(g.s.object(skite).is_tapped());
    assert!(!g.s.object(plain).is_tapped());
}
