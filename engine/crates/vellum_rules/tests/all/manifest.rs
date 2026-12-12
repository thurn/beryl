//! Manifest and cloak by an effect ([`Effect::Manifest`], CR 701.40 and CR 701.58): the cards
//! enter one at a time as 2/2 face-down creatures, a cloaked one with ward {2}, and can be
//! turned face up for their mana cost if they are creature cards. Tested through decisions
//! with test-only cards.

use vellum_card::effect::build::{destroy, target};
use vellum_card::{
    Ability, CardDef, Effect, Face, Filter, ManaCost, Players, TargetKind, TargetSpec, Types,
};

use super::LAND;
use super::cast::{Game, cast, index_of, object_index};
use crate::facade::card::FaceIx;
use crate::facade::ids::Slot;
use crate::facade::state::{Memo, Zone};
use crate::facade::{CardTable, Choice, DecisionKind, Opt, Profile};

const W: ManaCost = ManaCost::new(0, [1, 0, 0, 0, 0, 0]);

static MANIFEST_TWO_EFFECT: Effect = Effect::manifest_top(&Players::You, 2);
static CLOAK_ONE_EFFECT: Effect = Effect::cloak_top(&Players::You, 1);

/// A free sorcery: "Manifest the top two cards of your library."
static MANIFEST_TWO: CardDef = vellum_card::definition::card(
    "Test Manifest Two",
    &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&MANIFEST_TWO_EFFECT)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// A free sorcery: "Cloak the top card of your library."
static CLOAK_ONE: CardDef = vellum_card::definition::card(
    "Test Cloak One",
    &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&CLOAK_ONE_EFFECT)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// A 3/3 creature for {W}.
static BEAR: CardDef = vellum_card::definition::card(
    "Test Manifest Bear",
    &[Face {
        types: Types::CREATURE,
        cost: W,
        power: Some(3),
        toughness: Some(3),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// An instant for {W}, which manifested can't be turned face up.
static TRICK: CardDef = vellum_card::definition::card(
    "Test Manifest Trick",
    &[Face {
        types: Types::INSTANT,
        cost: W,
        abilities: &[Ability::spell().effect(&MANIFEST_TWO_EFFECT)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// A free instant: "Destroy target creature."
static KILL: CardDef = vellum_card::definition::card(
    "Test Manifest Kill",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::one(
                TargetKind::Permanent,
                Filter::Types(Types::CREATURE),
            )])
            .effect(&destroy(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &MANIFEST_TWO, &CLOAK_ONE, &BEAR, &TRICK, &KILL]);

fn game() -> Game {
    Game::with(
        &CARDS,
        &[
            (10, LAND.name),
            (1, MANIFEST_TWO.name),
            (1, CLOAK_ONE.name),
            (3, BEAR.name),
            (2, TRICK.name),
            (2, KILL.name),
        ],
        Profile::EXACT,
    )
}

/// Casts the free sorcery `name` from hand and resolves it.
fn resolve_sorcery(g: &mut Game, name: &str) {
    let me = g.me;
    let spell = g.give(me, name, Zone::Hand);
    g.pick(cast(spell));
    g.pass_both();
}

fn manifested_memo(g: &Game, slot: Slot) -> bool {
    g.s.memos(slot)
        .iter()
        .any(|m| matches!(m, Memo::Manifested))
}

fn offers_turning_up(g: &mut Game, slot: Slot) -> bool {
    let d = g.current();
    index_of(&d, Opt::TurnFaceUp(slot)).is_some()
}

/// Casts the opponent's free "Destroy target creature." at `at`, and stops once a player has
/// priority. Returns how many entries are on the stack then.
fn kill_at(g: &mut Game, at: Slot) -> usize {
    let them = g.them;
    let kill = g.give(them, KILL.name, Zone::Hand);
    g.main(them);
    g.pick(cast(kill));
    loop {
        let d = g.current();
        if d.kind == DecisionKind::Priority {
            break;
        }
        let choice = object_index(&d, at).unwrap_or(Choice(0));
        g.choose(choice);
    }
    g.s.stack().len()
}

#[test]
fn manifesting_two_cards_puts_each_top_card_face_down_in_turn() {
    let mut g = game();
    let me = g.me;
    g.main(me);
    let second = g.on_top(me, TRICK.name);
    let first = g.on_top(me, BEAR.name);
    let library = g.s.library(me).len();
    resolve_sorcery(&mut g, MANIFEST_TWO.name);
    for slot in [first, second] {
        let o = g.s.object(slot);
        assert_eq!((o.zone(), o.face()), (Zone::Battlefield, FaceIx::DOWN));
        assert!(manifested_memo(&g, slot));
        assert!(g.s.manifested(slot));
        assert_eq!(g.s.controller(slot), me);
    }
    // The sorcery itself came from the library too.
    assert_eq!(g.s.library(me).len(), library - 3);
}

#[test]
fn a_manifested_creature_card_turns_face_up_for_its_mana_cost_and_an_instant_never() {
    let mut g = game();
    let me = g.me;
    g.main(me);
    g.give(me, LAND.name, Zone::Battlefield);
    let trick = g.on_top(me, TRICK.name);
    let bear = g.on_top(me, BEAR.name);
    resolve_sorcery(&mut g, MANIFEST_TWO.name);
    assert!(!offers_turning_up(&mut g, trick), "CR 701.40g");
    assert!(offers_turning_up(&mut g, bear));
    g.pick(Opt::TurnFaceUp(bear));
    assert_eq!(g.s.object(bear).face(), FaceIx::FRONT);
}

#[test]
fn a_cloaked_permanent_has_ward_two_until_it_turns_face_up() {
    let mut g = game();
    let me = g.me;
    g.main(me);
    g.give(me, LAND.name, Zone::Battlefield);
    let bear = g.on_top(me, BEAR.name);
    resolve_sorcery(&mut g, CLOAK_ONE.name);
    assert_eq!(g.s.object(bear).face(), FaceIx::DOWN_WARD);
    assert!(manifested_memo(&g, bear));
    assert_eq!(kill_at(&mut g, bear), 2, "the ward trigger is on the stack");

    let mut g = game();
    let me = g.me;
    g.main(me);
    g.give(me, LAND.name, Zone::Battlefield);
    let bear = g.on_top(me, BEAR.name);
    resolve_sorcery(&mut g, CLOAK_ONE.name);
    g.pick(Opt::TurnFaceUp(bear));
    assert_eq!(g.s.object(bear).face(), FaceIx::FRONT);
    assert_eq!(kill_at(&mut g, bear), 1, "no ward once face up");
}

#[test]
fn a_copy_of_a_cloaked_permanent_is_a_two_two_with_ward() {
    let mut g = game();
    let me = g.me;
    g.main(me);
    let bear = g.on_top(me, BEAR.name);
    resolve_sorcery(&mut g, CLOAK_ONE.name);
    let (card, face) = g.s.definition(bear).record(&g.t);
    let copied = g.t.def(card).face(face);
    assert!(std::ptr::eq(
        g.t.def(card),
        &raw const vellum_card::FACE_DOWN_WARD_CARD
    ));
    assert_eq!((copied.power, copied.toughness), (Some(2), Some(2)));
    assert!(copied.abilities.iter().any(|a| a.ward_cost().is_some()));
}

#[test]
fn a_face_down_permanent_with_no_memo_reads_as_manifested_as_manifest_dread_leaves_it() {
    let mut g = game();
    let me = g.me;
    let bear = g.give(me, BEAR.name, Zone::Battlefield);
    g.s.board().set_face(bear, FaceIx::DOWN);
    assert!(g.s.memos(bear).iter().next().is_none());
    assert!(g.s.manifested(bear));
    g.s.board().remember(bear, Memo::Morphed).unwrap();
    assert!(!g.s.manifested(bear));
}
