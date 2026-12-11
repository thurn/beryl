//! "If this card would be put into a graveyard from anywhere, reveal it and shuffle it into
//! its owner's library instead", as Darksteel Colossus says (CR 614.1a, CR 113.6b): sacrificed,
//! discarded, milled or countered, the card ends in its owner's library and that library is
//! shuffled. Nothing dies, the replacement competes with Rest in Peace's for its owner's choice,
//! each copy replaces only its own move, an exile is no move to a graveyard, and a token copy
//! ceases to exist in the library as any token would.

use vellum_card::effect::build::{create_copy, target, you};
use vellum_card::{Regeneration, Replacement, SpecIx, Subject, TriggerEvent};

use super::LAND;
use super::cast::{Game, cast, object_index};
use crate::facade::card::{
    Ability, CardDef, Effect, Face, Keywords, Objects, TargetKind, TargetSpec, Trigger, Types,
};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{Event, Reason};
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile, Scratch};
use vellum_card::Purpose;

const CREATURE: Filter = Filter::Types(Types::CREATURE);
const ANY_CREATURE: &[TargetSpec] = &[TargetSpec::one(TargetKind::Permanent, CREATURE)];

/// An indestructible 11/11: "If this card would be put into a graveyard from anywhere, reveal
/// it and shuffle it into its owner's library instead."
static COLOSSUS: CardDef = vellum_card::definition::card(
    "Test Colossus",
    &[Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        power: Some(11),
        toughness: Some(11),
        keywords: Keywords::INDESTRUCTIBLE,
        abilities: &[
            Ability::replacing(&Replacement::this_shuffled_instead(Zone::Graveyard)).everywhere(),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
/// "Whenever a creature dies, you gain 10 life."
static MOURNER: CardDef = vellum_card::definition::card(
    "Test Mourner",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(
            &const { Trigger::of(TriggerEvent::Dies, Subject::A(CREATURE)) },
        )
        .effect(&vellum_card::effect::build::gain_life(you(), 10))])],
);
/// Rest in Peace's replacement: "If a card or token would be put into a graveyard from
/// anywhere, exile it instead."
static REST: CardDef = vellum_card::definition::card(
    "Test Rest",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::replacing(&Replacement::put_into(
            &Filter::Any,
            Zone::Graveyard,
            Zone::Exile,
        ))])],
);
/// A free instant: "Counter target spell."
static COUNTER: CardDef = vellum_card::definition::card(
    "Test Counter",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&Effect::Counter(Objects::Target(SpecIx::new(0))))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
/// A free instant: "Destroy target creature."
static SLAY: CardDef = vellum_card::definition::card(
    "Test Slay",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(ANY_CREATURE)
            .effect(&Effect::Destroy {
                objects: Objects::Target(SpecIx::new(0)),
                regeneration: Regeneration::Allowed,
            })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
/// A free instant: "Create a token that's a copy of target creature."
static FRACTURE: CardDef = vellum_card::definition::card(
    "Test Fracture",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(ANY_CREATURE)
            .effect(&create_copy(you(), target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND, &COLOSSUS, &MOURNER, &REST, &COUNTER, &SLAY, &FRACTURE,
]);

const DECK: &Decklist = &[
    (20, LAND.name),
    (2, COLOSSUS.name),
    (1, MOURNER.name),
    (1, REST.name),
    (1, COUNTER.name),
    (1, SLAY.name),
    (1, FRACTURE.name),
];

fn game() -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.x = Scratch::recording();
    g
}

/// Moves the object in `slot` into its owner's graveyard for `reason`, through the move
/// pipeline, as an instruction does.
fn put_into_graveyard(g: &mut Game, slot: Slot, reason: Reason) {
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    crate::facade::replacement::event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        slot,
        Zone::Graveyard,
        reason,
    )
    .unwrap();
}

/// The players whose libraries were shuffled, and the cards revealed, since the last call.
fn shuffled_and_revealed(g: &mut Game) -> (Vec<crate::facade::ids::Seat>, Vec<Slot>) {
    let mut shuffled = Vec::new();
    let mut revealed = Vec::new();
    for event in g.x.events.drain() {
        match event {
            Event::LibraryShuffled { player } => shuffled.push(player),
            Event::Reveal { slot, .. } => revealed.push(slot),
            _ => {}
        }
    }
    (shuffled, revealed)
}

#[test]
fn sacrificed_it_is_shuffled_into_its_owners_library() {
    let mut g = game();
    g.give(g.me, MOURNER.name, Zone::Battlefield);
    let colossus = g.give(g.me, COLOSSUS.name, Zone::Battlefield);
    let library = g.s.library(g.me).len();
    shuffled_and_revealed(&mut g);
    put_into_graveyard(&mut g, colossus, Reason::Sacrifice);
    assert_eq!(g.s.object(colossus).zone(), Zone::Library);
    assert_eq!(g.s.library(g.me).len(), library + 1);
    assert!(g.s.graveyard(g.me).is_empty());
    let (shuffled, revealed) = shuffled_and_revealed(&mut g);
    assert_eq!(shuffled, vec![g.me]);
    assert!(
        revealed.is_empty(),
        "every player saw it on the battlefield"
    );
    assert!(g.s.triggers().is_empty(), "it did not die");
}

#[test]
fn discarded_it_is_revealed_and_shuffled_into_its_owners_library() {
    let mut g = game();
    let colossus = g.give(g.them, COLOSSUS.name, Zone::Hand);
    let library = g.s.library(g.them).len();
    shuffled_and_revealed(&mut g);
    put_into_graveyard(&mut g, colossus, Reason::Discard);
    assert_eq!(g.s.object(colossus).zone(), Zone::Library);
    assert_eq!(g.s.library(g.them).len(), library + 1);
    let (shuffled, revealed) = shuffled_and_revealed(&mut g);
    assert_eq!(shuffled, vec![g.them]);
    assert_eq!(revealed, vec![colossus]);
}

#[test]
fn milled_it_stays_in_its_owners_library_and_the_library_is_shuffled() {
    let mut g = game();
    let colossus = g.on_top(g.me, COLOSSUS.name);
    let library = g.s.library(g.me).len();
    shuffled_and_revealed(&mut g);
    put_into_graveyard(&mut g, colossus, Reason::Mill);
    assert_eq!(g.s.object(colossus).zone(), Zone::Library);
    assert_eq!(g.s.library(g.me).len(), library);
    assert!(g.s.graveyard(g.me).is_empty());
    let (shuffled, revealed) = shuffled_and_revealed(&mut g);
    assert_eq!(shuffled, vec![g.me]);
    assert_eq!(revealed, vec![colossus]);
}

#[test]
fn countered_it_is_shuffled_into_its_owners_library() {
    let mut g = game();
    let colossus = g.give(g.me, COLOSSUS.name, Zone::Hand);
    let counter = g.give(g.me, COUNTER.name, Zone::Hand);
    let library = g.s.library(g.me).len();
    g.main(g.me);
    g.pick(cast(colossus));
    g.pick(cast(counter));
    g.pass_both();
    assert_eq!(g.s.object(colossus).zone(), Zone::Library);
    assert_eq!(g.s.library(g.me).len(), library + 1);
    assert_eq!(g.s.graveyard(g.me), &[counter]);
}

#[test]
fn destroyed_while_indestructible_it_stays_on_the_battlefield() {
    let mut g = game();
    let colossus = g.give(g.them, COLOSSUS.name, Zone::Battlefield);
    let slay = g.give(g.me, SLAY.name, Zone::Hand);
    g.main(g.me);
    g.pick(cast(slay));
    g.pass_both();
    assert_eq!(g.s.object(colossus).zone(), Zone::Battlefield);
}

/// Counters the colossus with Rest in Peace's replacement on the battlefield, and answers its
/// owner's choice of replacement with the permanent `pick` returns.
fn countered_beside_rest(pick: fn(colossus: Slot, rest: Slot) -> Slot) -> (Game, Slot) {
    let mut g = game();
    let rest = g.give(g.them, REST.name, Zone::Battlefield);
    let colossus = g.give(g.me, COLOSSUS.name, Zone::Hand);
    let counter = g.give(g.me, COUNTER.name, Zone::Hand);
    g.main(g.me);
    g.pick(cast(colossus));
    g.pick(cast(counter));
    g.pass_both();
    let d = g.current();
    assert_eq!(d.prompt.purpose, Purpose::Replace, "{d:?}");
    assert_eq!(d.player, g.me, "the owner of the spell chooses");
    let wanted = Opt::Object(pick(colossus, rest));
    let chosen = (0..d.len() as u16)
        .map(Choice)
        .find(|&c| d.candidates.option(c) == Some(wanted))
        .unwrap_or_else(|| panic!("{wanted:?} not offered in {d:?}"));
    g.choose(chosen);
    (g, colossus)
}

#[test]
fn beside_rest_in_peace_its_owner_chooses_the_library() {
    let (g, colossus) = countered_beside_rest(|colossus, _| colossus);
    assert_eq!(g.s.object(colossus).zone(), Zone::Library);
}

#[test]
fn beside_rest_in_peace_its_owner_chooses_exile() {
    let (g, colossus) = countered_beside_rest(|_, rest| rest);
    assert_eq!(g.s.object(colossus).zone(), Zone::Exile);
}

#[test]
fn each_copy_replaces_only_its_own_move_and_its_owner_shuffles_once() {
    let mut g = game();
    let first = g.give(g.me, COLOSSUS.name, Zone::Battlefield);
    let second = g.give(g.me, COLOSSUS.name, Zone::Battlefield);
    let library = g.s.library(g.me).len();
    shuffled_and_revealed(&mut g);
    put_into_graveyard(&mut g, first, Reason::Sacrifice);
    assert_eq!(g.s.object(first).zone(), Zone::Library);
    assert_eq!(g.s.object(second).zone(), Zone::Battlefield);
    assert_eq!(g.s.library(g.me).len(), library + 1);
    assert_eq!(shuffled_and_revealed(&mut g).0, vec![g.me]);

    // Both at once, as one batch: one shuffle.
    let third = g.give(g.me, COLOSSUS.name, Zone::Battlefield);
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    let both = [second, third].into_iter().collect();
    crate::facade::replacement::event::move_batch(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        both,
        Zone::Graveyard,
        Reason::Sacrifice,
        crate::facade::replacement::event::Entry::default(),
    )
    .unwrap();
    assert_eq!(g.s.object(second).zone(), Zone::Library);
    assert_eq!(g.s.object(third).zone(), Zone::Library);
    assert_eq!(shuffled_and_revealed(&mut g).0, vec![g.me]);
}

#[test]
fn exiled_it_stays_in_exile() {
    let mut g = game();
    let colossus = g.give(g.me, COLOSSUS.name, Zone::Battlefield);
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    crate::facade::replacement::event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        colossus,
        Zone::Exile,
        Reason::Effect,
    )
    .unwrap();
    assert_eq!(g.s.object(colossus).zone(), Zone::Exile);
    assert!(shuffled_and_revealed(&mut g).0.is_empty());
}

#[test]
fn a_token_copy_ceases_to_exist_instead_of_shuffling_a_card() {
    let mut g = game();
    let colossus = g.give(g.me, COLOSSUS.name, Zone::Battlefield);
    let fracture = g.give(g.me, FRACTURE.name, Zone::Hand);
    g.main(g.me);
    g.pick(cast(fracture));
    loop {
        let d = g.current();
        if d.kind == DecisionKind::Priority {
            break;
        }
        g.choose(object_index(&d, colossus).unwrap_or(Choice(0)));
    }
    g.pass_both();
    let token = (g.s.battlefield().iter().copied())
        .find(|&slot| g.s.object(slot).is_token())
        .expect("a token copy");
    let names = |g: &Game| {
        let mut names: Vec<_> = (g.s.library(g.me).iter())
            .map(|&slot| g.s.definition_name(&g.t, slot))
            .collect();
        names.sort_unstable();
        names
    };
    let library = names(&g);
    put_into_graveyard(&mut g, token, Reason::Sacrifice);
    // The state-based action that ends a token outside the battlefield (CR 704.5d).
    crate::facade::sba::check(&mut g.s, &g.t, &mut g.x.events).unwrap();
    assert_eq!(
        names(&g),
        library,
        "the shuffle dealt no card to the token's slot"
    );
    assert!(!g.s.library(g.me).contains(&token));
    assert_eq!(g.s.object(colossus).zone(), Zone::Battlefield);
}

#[test]
fn a_game_with_the_card_may_ask_its_owner_to_choose() {
    let g = game();
    assert!(
        g.t.replaces_any()
            .replaces(crate::facade::replacement::event::ReplacementKind::MoveChoice)
    );
}
