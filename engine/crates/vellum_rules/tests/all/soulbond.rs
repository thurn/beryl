//! Soulbond, with test-only cards: when each of its two abilities pairs creatures, what a
//! pair gives the static ability that reads it, and what breaks a pair for good.
//!
//! Implements: none. Exercises CR 702.95 (soulbond).

use vellum_card::prelude::*;

use super::LAND;
use super::cast::{Game, cast};
use super::events::with_game;
use crate::facade::card::Purpose;
use crate::facade::continuous;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{self, Reason};
use crate::facade::state::Duration;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

const fn creature(power: i8, toughness: i8, abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::CREATURE,
        power: Some(power),
        toughness: Some(toughness),
        abilities,
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

/// The paired creatures' bonus, as Wolfir Silverheart's: "As long as this creature is paired
/// with another creature, each of those creatures gets +4/+4."
static BONUS: LayerSpec = LayerSpec {
    affected: Objects::Pair,
    condition: Some(Condition::Paired(Objects::This)),
    modifications: &[Modification::ModifyPt(4, 4)],
};

/// A 4/4 with soulbond and the bonus, the shape of Wolfir Silverheart.
static BONDER: CardDef = card(
    "Test Bonder",
    &[creature(
        4,
        4,
        &[
            Ability::soulbond(),
            Ability::soulbond_other(),
            Ability::static_ability(&BONUS),
        ],
    )],
);
/// A second soulbond creature, so that two can be told apart.
static OTHER_BONDER: CardDef = card(
    "Test Other Bonder",
    &[creature(
        1,
        1,
        &[
            Ability::soulbond(),
            Ability::soulbond_other(),
            Ability::static_ability(&BONUS),
        ],
    )],
);
static BEAR: CardDef = card("Test Bear", &[creature(2, 2, &[])]);
static ELF: CardDef = card("Test Elf", &[creature(1, 1, &[])]);
/// A 1/1 with nothing, whose controller gains control of permanents in the tests.
static THIEF: CardDef = card("Test Thief", &[creature(1, 1, &[])]);

/// "Each creature named Test Bear is an artifact and no other card type": an enchantment
/// that makes the Bear stop being a creature while it is on the battlefield.
static PETRIFY: LayerSpec = LayerSpec {
    affected: Objects::All {
        zone: Zone::Battlefield,
        filter: Filter::Named("Test Bear"),
    },
    condition: None,
    modifications: &[Modification::SetTypes(Types::ARTIFACT)],
};
static PETRIFIER: CardDef = card(
    "Test Petrifier",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&PETRIFY)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &BONDER,
    &OTHER_BONDER,
    &BEAR,
    &ELF,
    &THIEF,
    &PETRIFIER,
]);

const DECK: &Decklist = &[
    (30, LAND.name),
    (2, BONDER.name),
    (2, OTHER_BONDER.name),
    (2, BEAR.name),
    (2, ELF.name),
    (1, THIEF.name),
    (1, PETRIFIER.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn mine(g: &mut Game, name: &str) -> Slot {
    g.give(g.me, name, Zone::Battlefield)
}

/// Casts the card named `name` from the starting player's hand and lets the spell resolve,
/// leaving its triggers on the stack. Returns the permanent.
fn enter(g: &mut Game, name: &str) -> Slot {
    let slot = g.give(g.me, name, Zone::Hand);
    g.pick(cast(slot));
    g.pass_both();
    slot
}

/// Passes until the open decision is the pairing question, which it returns, or until the
/// stack is empty, `None`.
fn pair_question(g: &mut Game) -> Option<crate::facade::Decision> {
    loop {
        if g.s.stack().is_empty() && g.s.triggers().is_empty() {
            return None;
        }
        let d = g.current();
        match d.kind {
            DecisionKind::ChooseUpTo if d.prompt.purpose == Purpose::Pair => return Some(d),
            DecisionKind::Priority => g.pass_both(),
            _ => g.choose(Choice(0)),
        }
    }
}

/// Answers the next pairing question with `slot`.
fn pair_with(g: &mut Game, slot: Slot) {
    pair_question(g).expect("a pairing question");
    g.pick(Opt::Object(slot));
}

/// Resolves everything left, declining any pairing question.
fn resolve_all(g: &mut Game) {
    while let Some(_) = pair_question(g) {
        g.pick(Opt::Done);
    }
}

fn pt(g: &mut Game, slot: Slot) -> (i64, i64) {
    continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    (
        g.s.power(&g.t, slot).into(),
        g.s.toughness(&g.t, slot).into(),
    )
}

fn leave(g: &mut Game, slot: Slot) {
    event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        slot,
        Zone::Graveyard,
        Reason::Destroy,
    )
    .unwrap();
}

/// Runs the state-based checks, which end a broken pair, as a player about to get priority
/// would.
fn check_states(g: &mut Game) {
    g.current();
    crate::facade::sba::check(&mut g.s, &g.t, &mut g.x.events).unwrap();
    continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
}

/// `by`'s controller gains control of the permanent in `slot`, as a resolving ability would.
fn gain_control(g: &mut Game, by: Slot, slot: Slot) {
    continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    let stolen = g.s.object_ref(slot);
    with_game(&g.t, &mut g.s, &mut g.x, by, |game, resolution| {
        let stolen = game.state().permanent(stolen).unwrap();
        continuous::gain_control(game, resolution, stolen, Duration::Indefinite).unwrap();
    });
    continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
}

/// A soulbond creature and a creature paired by its first ability.
fn paired_with_bear(g: &mut Game) -> (Slot, Slot) {
    let bear = mine(g, BEAR.name);
    let bonder = enter(g, BONDER.name);
    pair_with(g, bear);
    resolve_all(g);
    (bonder, bear)
}

#[test]
fn entering_beside_an_unpaired_creature_pairs_them_and_both_get_the_bonus() {
    let mut g = game();
    let (bonder, bear) = paired_with_bear(&mut g);
    assert_eq!(g.s.paired_with(bonder), Some(bear));
    assert_eq!(g.s.paired_with(bear), Some(bonder));
    assert_eq!(pt(&mut g, bonder), (8, 8));
    assert_eq!(pt(&mut g, bear), (6, 6));
}

#[test]
fn declining_pairs_nothing() {
    let mut g = game();
    let bear = mine(&mut g, BEAR.name);
    let bonder = enter(&mut g, BONDER.name);
    pair_question(&mut g).expect("a pairing question");
    g.pick(Opt::Done);
    resolve_all(&mut g);
    assert_eq!(g.s.paired_with(bonder), None);
    assert_eq!(pt(&mut g, bonder), (4, 4));
    assert_eq!(pt(&mut g, bear), (2, 2));
}

#[test]
fn another_creature_entering_pairs_with_an_unpaired_soulbond_creature() {
    let mut g = game();
    let bonder = mine(&mut g, BONDER.name);
    let elf = enter(&mut g, ELF.name);
    let d = pair_question(&mut g).expect("the second ability asks");
    assert_eq!(d.len(), 2, "the Elf or the end: {d:?}");
    g.pick(Opt::Object(elf));
    assert_eq!(g.s.paired_with(bonder), Some(elf));
    assert_eq!(pt(&mut g, elf), (5, 5));
}

#[test]
fn a_creature_already_paired_cannot_be_paired_again() {
    let mut g = game();
    let (bonder, bear) = paired_with_bear(&mut g);
    // Neither soulbond ability triggers: every other creature is paired, and so is the
    // soulbond creature an entering creature would pair with.
    let other = enter(&mut g, OTHER_BONDER.name);
    assert!(pair_question(&mut g).is_none());
    assert_eq!(g.s.paired_with(other), None);
    assert_eq!(g.s.paired_with(bonder), Some(bear));
    // A creature entering next pairs with the unpaired soulbond creature only.
    let elf = enter(&mut g, ELF.name);
    let d = pair_question(&mut g).expect("the unpaired soulbond creature asks");
    assert_eq!(d.len(), 2, "the Elf or the end: {d:?}");
    g.pick(Opt::Object(elf));
    resolve_all(&mut g);
    assert_eq!(g.s.paired_with(other), Some(elf));
    assert_eq!(g.s.paired_with(bonder), Some(bear));
}

#[test]
fn pairing_fails_if_the_entering_creature_left_before_the_ability_resolves() {
    let mut g = game();
    let bonder = mine(&mut g, BONDER.name);
    let elf = enter(&mut g, ELF.name);
    assert_eq!(g.s.stack().len(), 1, "the second ability triggered");
    leave(&mut g, elf);
    assert!(
        pair_question(&mut g).is_none(),
        "nothing to pair with is asked"
    );
    assert_eq!(g.s.paired_with(bonder), None);
}

#[test]
fn pairing_fails_if_the_soulbond_creature_left_before_its_ability_resolves() {
    let mut g = game();
    let bear = mine(&mut g, BEAR.name);
    let bonder = enter(&mut g, BONDER.name);
    assert_eq!(g.s.stack().len(), 1, "the first ability triggered");
    leave(&mut g, bonder);
    assert!(pair_question(&mut g).is_none());
    assert_eq!(g.s.paired_with(bear), None);
}

#[test]
fn a_partner_leaving_unpairs_the_other_which_can_pair_again() {
    let mut g = game();
    let (bonder, bear) = paired_with_bear(&mut g);
    leave(&mut g, bear);
    assert_eq!(g.s.paired_with(bonder), None);
    assert_eq!(pt(&mut g, bonder), (4, 4));
    let elf = enter(&mut g, ELF.name);
    pair_with(&mut g, elf);
    assert_eq!(g.s.paired_with(bonder), Some(elf));
    assert_eq!(pt(&mut g, bonder), (8, 8));
}

#[test]
fn a_change_of_control_breaks_the_pair_and_its_return_does_not_mend_it() {
    let mut g = game();
    let (bonder, bear) = paired_with_bear(&mut g);
    let thief = g.give(g.them, THIEF.name, Zone::Battlefield);
    gain_control(&mut g, thief, bear);
    assert_eq!(
        g.s.paired_with(bonder),
        None,
        "one player no longer controls both"
    );
    assert_eq!(pt(&mut g, bonder), (4, 4));
    assert_eq!(pt(&mut g, bear), (2, 2));
    check_states(&mut g);
    // Control returns: the creatures stay unpaired.
    gain_control(&mut g, bonder, bear);
    check_states(&mut g);
    assert_eq!(g.s.controller(bear), g.me);
    assert_eq!(g.s.paired_with(bonder), None);
    assert_eq!(pt(&mut g, bonder), (4, 4));
}

#[test]
fn a_partner_that_stops_being_a_creature_is_unpaired_for_good() {
    let mut g = game();
    let (bonder, bear) = paired_with_bear(&mut g);
    let petrifier = mine(&mut g, PETRIFIER.name);
    assert_eq!(
        pt(&mut g, bonder),
        (4, 4),
        "the Bear is a noncreature artifact"
    );
    assert_eq!(g.s.paired_with(bonder), None);
    check_states(&mut g);
    leave(&mut g, petrifier);
    check_states(&mut g);
    assert_eq!(
        pt(&mut g, bear),
        (2, 2),
        "a creature again, and still unpaired"
    );
    assert_eq!(g.s.paired_with(bonder), None);
}

#[test]
fn two_soulbond_creatures_pair_through_either_trigger_but_not_both() {
    let mut g = game();
    let bonder = mine(&mut g, BONDER.name);
    let other = enter(&mut g, OTHER_BONDER.name);
    assert_eq!(
        g.s.stack().len() + g.s.triggers().len(),
        2,
        "each one's ability triggered"
    );
    let d = pair_question(&mut g).expect("the first trigger to resolve asks");
    assert!(
        d.len() == 2,
        "the other soulbond creature or the end: {d:?}"
    );
    let partner = if g.s.paired_with(bonder).is_none() {
        // Whichever asks, its only creature to pair with is the other soulbond creature.
        match d.candidates.option(Choice(1)) {
            Some(Opt::Object(slot)) => slot,
            other => panic!("{other:?}"),
        }
    } else {
        unreachable!()
    };
    g.pick(Opt::Object(partner));
    assert!(
        pair_question(&mut g).is_none(),
        "the second trigger pairs nothing"
    );
    assert_eq!(g.s.paired_with(bonder), Some(other));
    assert_eq!(g.s.paired_with(other), Some(bonder));
}

#[test]
fn a_pair_survives_the_move_to_the_large_layout() {
    let mut g = game();
    let (bonder, bear) = paired_with_bear(&mut g);
    let mut large =
        g.s.try_relayout::<vellum_kernel::Large>(&g.t)
            .expect("relayout to Large");
    continuous::layers::refresh(
        &mut large,
        &g.t,
        &mut crate::facade::Scratch::default().events,
    )
    .unwrap();
    let slot = |s: Slot| <vellum_kernel::Large as vellum_kernel::Layout>::Slot::from(s);
    assert_eq!(large.paired_with(slot(bonder)), Some(slot(bear)));
    assert_eq!(i64::from(large.power(&g.t, slot(bonder))), 8);
}
