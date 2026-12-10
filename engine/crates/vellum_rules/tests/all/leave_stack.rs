//! Where a spell goes as it leaves the stack: rebound and buyback as it resolves, and the
//! aftermath half of a split card whenever it leaves, with test-only cards.

use vellum_card::definition::Shape;
use vellum_card::effect::build::{destroy, gain_life, target, you};
use vellum_card::{card, card_with_shape};

use super::LAND;
use super::cast::{Game, cast, index_of};
use crate::facade::card::{
    Ability, CardDef, CastingOption, Castings, Face, FaceIx, ManaCost, TargetKind, TargetSpec,
    Types,
};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{Reason, move_one};
use crate::facade::state::{TurnStep, Zone};
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile, game};

/// "You gain 2 life. Rebound."
static REBOUND: CardDef = card(
    "Test Rebound",
    &[Face::EMPTY
        .types(Types::SORCERY)
        .cost(ManaCost::generic(1))
        .abilities(&[
            Ability::spell().effect(&gain_life(you(), 2)),
            Ability::rebound(),
        ])],
);

/// "You gain 2 life. Rebound." with "You may cast this card from your graveyard", so that it
/// can be cast from somewhere other than a hand.
static GRAVEYARD_REBOUND: CardDef = card(
    "Test Graveyard Rebound",
    &[Face::EMPTY
        .types(Types::SORCERY)
        .cost(ManaCost::generic(1))
        .abilities(&[
            Ability::spell().effect(&gain_life(you(), 2)),
            Ability::rebound(),
            Ability::cast_self_from(Zone::Graveyard),
        ])],
);

const TARGET_CREATURE: [TargetSpec; 1] = [TargetSpec::one(
    TargetKind::Permanent,
    Filter::Types(Types::CREATURE),
)];

/// "Destroy target creature. Rebound."
static REBOUND_KILL: CardDef = card(
    "Test Rebound Kill",
    &[Face::EMPTY
        .types(Types::INSTANT)
        .cost(ManaCost::generic(1))
        .abilities(&[
            Ability::spell()
                .targeting(&TARGET_CREATURE)
                .effect(&destroy(target())),
            Ability::rebound(),
        ])],
);

/// "You gain 1 life. Buyback {2}"
static BUYBACK: CardDef = card(
    "Test Buyback",
    &[Face {
        casting: &[CastingOption::Buyback(ManaCost::generic(2))],
        ..Face::EMPTY
            .types(Types::INSTANT)
            .cost(ManaCost::generic(1))
            .abilities(&[Ability::spell().effect(&gain_life(you(), 1))])
    }],
);

/// "Destroy target creature. Buyback {1}"
static BUYBACK_KILL: CardDef = card(
    "Test Buyback Kill",
    &[Face {
        casting: &[CastingOption::Buyback(ManaCost::generic(1))],
        ..Face::EMPTY
            .types(Types::INSTANT)
            .cost(ManaCost::generic(1))
            .abilities(&[Ability::spell()
                .targeting(&TARGET_CREATURE)
                .effect(&destroy(target()))])
    }],
);

const SPLIT: Shape = Shape::Split { fuse: false };

/// "Test Cut": "You gain 1 life." // "Test Ribbons": "You gain 3 life. Aftermath"
static AFTERMATH: CardDef = card_with_shape(
    "Test Cut // Test Ribbons",
    SPLIT,
    &[
        Face::EMPTY
            .types(Types::SORCERY)
            .cost(ManaCost::generic(1))
            .abilities(&[Ability::spell().effect(&gain_life(you(), 1))])
            .for_shape(SPLIT, FaceIx::FRONT),
        Face {
            name: "Test Ribbons",
            casting: &[CastingOption::Aftermath],
            ..Face::EMPTY
                .types(Types::SORCERY)
                .cost(ManaCost::generic(1))
                .abilities(&[Ability::spell().effect(&gain_life(you(), 3))])
                .for_shape(SPLIT, FaceIx::BACK)
        },
    ],
);

static BEAR: CardDef = card(
    "Test Leave Bear",
    &[Face {
        power: Some(2),
        toughness: Some(2),
        ..Face::EMPTY
            .types(Types::CREATURE)
            .cost(ManaCost::generic(2))
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &REBOUND,
    &GRAVEYARD_REBOUND,
    &REBOUND_KILL,
    &BUYBACK,
    &BUYBACK_KILL,
    &AFTERMATH,
    &BEAR,
]);
const DECK: &Decklist = &[
    (30, LAND.name),
    (2, REBOUND.name),
    (1, GRAVEYARD_REBOUND.name),
    (1, REBOUND_KILL.name),
    (1, BUYBACK.name),
    (1, BUYBACK_KILL.name),
    (1, AFTERMATH.name),
    (4, BEAR.name),
];

/// The card's first casting option: buyback or aftermath.
const FIRST: Castings = Castings::only(0);

fn game(lands: usize) -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for _ in 0..lands {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    g
}

/// Passes, declares nothing and plays nothing until the turn after this one begins.
fn to_next_turn(g: &mut Game) {
    let active = g.s.turn().active();
    while g.s.turn().active() == active {
        g.decide();
        g.choose(Choice(0));
    }
}

/// Passes through the opponent's turn to the first decision of P0's next turn: the rebound
/// cast offered in their upkeep, when there is one to offer. Priority with nothing to do but
/// pass is not given, so nothing comes before it.
fn to_my_upkeep(g: &mut Game) {
    to_next_turn(g);
    to_my_turn(g);
}

/// Answers each decision with its first answer until one comes in P0's turn, which is left
/// open: the engine moves to the next turn only as it looks for the next decision.
fn to_my_turn(g: &mut Game) {
    g.decide();
    while g.s.turn().active() != g.me {
        g.choose(Choice(0));
        g.decide();
    }
}

/// The open cast offer's cast of `slot`, if it offers one.
fn offered_cast(g: &mut Game, slot: Slot) -> Option<Choice> {
    let d = g.decide();
    if d.kind != DecisionKind::CastOffer {
        return None;
    }
    (0..d.len())
        .map(|i| Choice(i as u16))
        .find(|&c| matches!(d.candidates.option(c), Some(Opt::Cast { slot: s, .. }) if s == slot))
}

fn counter_spell(g: &mut Game, slot: Slot) {
    let spell = g.s.spell(g.s.object_ref(slot)).unwrap();
    let mut game = game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    assert!(crate::facade::actions::counter::counter(&mut game, spell, Zone::Graveyard).unwrap());
}

fn life(g: &Game) -> i16 {
    g.s.player(g.me).life()
}

#[test]
fn rebound_exiles_a_spell_cast_from_hand_and_casts_it_free_at_the_next_upkeep() {
    let mut g = game(0);
    let land = g.give(g.me, LAND.name, Zone::Battlefield);
    let spell = g.give(g.me, REBOUND.name, Zone::Hand);
    g.pick(cast(spell));
    g.pass_both();
    assert_eq!(life(&g), 22);
    assert_eq!(g.s.object(spell).zone(), Zone::Exile);
    assert_eq!(g.s.delayed().len(), 1);
    // With no land left, the cast at the upkeep pays nothing.
    move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        land,
        Zone::Graveyard,
        Reason::Effect,
    )
    .unwrap();

    // Not at the opponent's upkeep: "your next upkeep".
    to_next_turn(&mut g);
    assert_eq!(g.s.object(spell).zone(), Zone::Exile);
    assert_eq!(g.s.delayed().len(), 1);

    to_my_turn(&mut g);
    assert_eq!(g.s.turn().step(), TurnStep::Upkeep);
    let choice = offered_cast(&mut g, spell).expect("the rebound cast is offered");
    g.choose(choice);
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    g.pass_both();
    assert_eq!(life(&g), 24);
    // Cast from exile, so it is not exiled again: it goes to the graveyard.
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
    assert!(g.s.delayed().is_empty());
}

#[test]
fn the_rebound_cast_is_optional_and_a_declined_card_stays_in_exile() {
    let mut g = game(1);
    let spell = g.give(g.me, REBOUND.name, Zone::Hand);
    g.pick(cast(spell));
    g.pass_both();
    to_my_upkeep(&mut g);
    assert!(offered_cast(&mut g, spell).is_some());
    g.pick(Opt::Pass);
    assert_eq!(g.s.object(spell).zone(), Zone::Exile);
    assert_eq!(life(&g), 22);
    assert!(g.s.delayed().is_empty());
}

#[test]
fn rebound_does_nothing_for_a_spell_cast_from_somewhere_other_than_a_hand() {
    let mut g = game(1);
    let spell = g.give(g.me, GRAVEYARD_REBOUND.name, Zone::Graveyard);
    g.pick(cast(spell));
    g.pass_both();
    assert_eq!(life(&g), 22);
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
    assert!(g.s.delayed().is_empty());
}

#[test]
fn a_countered_rebound_spell_goes_to_the_graveyard() {
    let mut g = game(1);
    let spell = g.give(g.me, REBOUND.name, Zone::Hand);
    g.pick(cast(spell));
    counter_spell(&mut g, spell);
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
    assert!(g.s.delayed().is_empty());
    assert_eq!(life(&g), 20);
}

#[test]
fn a_rebound_card_with_no_legal_target_is_not_cast_and_stays_in_exile() {
    let mut g = game(1);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    let spell = g.give(g.me, REBOUND_KILL.name, Zone::Hand);
    g.pick(cast(spell));
    g.pass_both();
    assert_eq!(g.s.object(bear).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(spell).zone(), Zone::Exile);
    to_my_upkeep(&mut g);
    assert!(offered_cast(&mut g, spell).is_none());
    assert_eq!(g.s.object(spell).zone(), Zone::Exile);
    assert!(g.s.delayed().is_empty());
}

#[test]
fn a_rebound_spell_whose_target_became_illegal_goes_to_the_graveyard() {
    let mut g = game(1);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    let spell = g.give(g.me, REBOUND_KILL.name, Zone::Hand);
    g.pick(cast(spell));
    move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        bear,
        Zone::Hand,
        Reason::Effect,
    )
    .unwrap();
    g.pass_both();
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
    assert!(g.s.delayed().is_empty());
}

#[test]
fn buyback_returns_the_spell_to_its_owners_hand_as_it_resolves() {
    let mut g = game(3);
    let spell = g.give(g.me, BUYBACK.name, Zone::Hand);
    let with_buyback = Opt::Cast {
        slot: spell,
        face: FaceIx::FRONT,
        costs: FIRST,
    };
    assert!(index_of(&g.current(), cast(spell)).is_some());
    g.pick(with_buyback);
    assert_eq!(g.s.stack()[0].costs(), FIRST);
    g.pass_both();
    assert_eq!(life(&g), 21);
    assert_eq!(g.s.object(spell).zone(), Zone::Hand);

    // The three lands paid {1} and {2}: nothing is left for buyback, so it is not offered.
    assert!(index_of(&g.current(), with_buyback).is_none());
    let mut g = game(1);
    let spell = g.give(g.me, BUYBACK.name, Zone::Hand);
    g.pick(cast(spell));
    g.pass_both();
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
}

#[test]
fn a_countered_buyback_spell_goes_to_the_graveyard() {
    let mut g = game(3);
    let spell = g.give(g.me, BUYBACK.name, Zone::Hand);
    g.pick(Opt::Cast {
        slot: spell,
        face: FaceIx::FRONT,
        costs: FIRST,
    });
    counter_spell(&mut g, spell);
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
}

#[test]
fn a_buyback_spell_whose_target_became_illegal_goes_to_the_graveyard() {
    let mut g = game(2);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    let spell = g.give(g.me, BUYBACK_KILL.name, Zone::Hand);
    g.pick(Opt::Cast {
        slot: spell,
        face: FaceIx::FRONT,
        costs: FIRST,
    });
    move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        bear,
        Zone::Hand,
        Reason::Effect,
    )
    .unwrap();
    g.pass_both();
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
}

fn ribbons(slot: Slot, costs: Castings) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::BACK,
        costs,
    }
}

#[test]
fn the_aftermath_half_is_cast_only_from_a_graveyard_and_then_exiled() {
    let mut g = game(2);
    let split = g.give(g.me, AFTERMATH.name, Zone::Hand);
    let offers = g.current();
    assert!(index_of(&offers, cast(split)).is_some());
    assert!(index_of(&offers, ribbons(split, Castings::NONE)).is_none());
    assert!(index_of(&offers, ribbons(split, FIRST)).is_none());

    // The other half is cast from the hand and goes to the graveyard.
    g.pick(cast(split));
    g.pass_both();
    assert_eq!(life(&g), 21);
    assert_eq!(g.s.object(split).zone(), Zone::Graveyard);

    let offers = g.current();
    assert!(index_of(&offers, cast(split)).is_none());
    assert!(index_of(&offers, ribbons(split, Castings::NONE)).is_none());
    g.pick(ribbons(split, FIRST));
    g.pass_both();
    assert_eq!(life(&g), 24);
    assert_eq!(g.s.object(split).zone(), Zone::Exile);
}

#[test]
fn a_countered_aftermath_half_is_exiled() {
    let mut g = game(1);
    let split = g.give(g.me, AFTERMATH.name, Zone::Graveyard);
    g.pick(ribbons(split, FIRST));
    counter_spell(&mut g, split);
    assert_eq!(g.s.object(split).zone(), Zone::Exile);
    assert_eq!(life(&g), 20);
}
