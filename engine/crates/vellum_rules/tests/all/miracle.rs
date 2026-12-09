//! Miracle: a card revealed as it is drawn, the first its owner drew this turn, and cast for its
//! miracle cost as the linked trigger resolves, with test-only cards.

use vellum_card::prelude::{Ability, CardDef, Face, Types, draw, gain_life, you};
use vellum_card::{CastingOption, Castings, FaceIx, ManaCost, Players, RuleChange, SpellCost};

use super::LAND;
use super::cast::{Game, PONDER, cast, index_of};
use crate::facade::bitboard::Bitboard;
use crate::facade::card::{ManaColor, Purpose};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{self, Entry, Reason};
use crate::facade::state::{TurnStep, Zone, ZoneKey};
use crate::facade::table::Capability;
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, Opt, Profile, miracle_payable,
};

/// A sorcery costing {4}{W}{W}: "You gain 5 life. Miracle {W}".
static MIRACLE: CardDef = CardDef {
    name: "Test Miracle",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::new(4, [2, 0, 0, 0, 0, 0]),
        types: Types::SORCERY,
        casting: &[CastingOption::Miracle(ManaCost::new(0, [1, 0, 0, 0, 0, 0]))],
        abilities: &[
            Ability::spell().effect(&gain_life(you(), 5)),
            Ability::miracle(),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// An instant: "Draw a card."
static QUICK_DRAW: CardDef = CardDef {
    name: "Test Quick Draw",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell().effect(&draw(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// A sorcery: "Draw three cards."
static DRAW_THREE: CardDef = CardDef {
    name: "Test Draw Three",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&draw(you(), 3))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// "Spells cost {1} more to cast."
static TAX_RULE: RuleChange =
    RuleChange::spell_costs(Players::EachPlayer, Filter::Any, SpellCost::More(1));
static TAX: CardDef = CardDef {
    name: "Test Tax",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&TAX_RULE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static CARDS: CardTable =
    CardTable::new(&[&LAND, &MIRACLE, &QUICK_DRAW, &DRAW_THREE, &PONDER, &TAX]);

const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Miracle"),
    (2, "Test Quick Draw"),
    (2, "Test Draw Three"),
    (2, "Test Ponder"),
    (1, "Test Tax"),
];

/// The cast of the card in `slot` for its miracle cost, its face's only casting option.
fn for_miracle(slot: Slot) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    }
}

/// A game in which each player has `lands` untapped lands that tap for {W}.
fn setup(lands: usize) -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    assert!(g.t.can(Capability::Miracle));
    for player in [g.me, g.them] {
        for _ in 0..lands {
            g.give(player, LAND.name, Zone::Battlefield);
        }
    }
    g
}

/// Passes priority until a player is asked whether to reveal a card for miracle.
fn to_miracle_question(g: &mut Game) -> Decision {
    for _ in 0..40 {
        let d = g.decide();
        if d.prompt.purpose == Purpose::Miracle {
            return d;
        }
        assert_eq!(d.kind, DecisionKind::Priority, "{d:?}");
        g.choose(Choice(0));
    }
    panic!("no miracle question");
}

/// Casts the card in `slot` from `player`'s hand, its cost already payable, and both players
/// pass once so that it resolves.
fn cast_and_pass(g: &mut Game, slot: Slot) {
    g.pick(cast(slot));
    g.pass_both();
}

/// Lets the miracle trigger resolve and casts `card` for its miracle cost from the offer.
fn cast_from_trigger(g: &mut Game, card: Slot) {
    // The trigger goes on the stack as the next decision is asked.
    g.current();
    assert_eq!(g.s.stack().len(), 1, "the miracle trigger waits alone");
    g.pass_both();
    let offer = g.current();
    assert_eq!(offer.kind, DecisionKind::CastOffer);
    assert_eq!(offer.prompt.purpose, Purpose::CastOffer);
    assert!(
        index_of(&offer, cast(card)).is_none(),
        "the mana cost is never offered"
    );
    g.pick(for_miracle(card));
    let spell = g.s.stack().last().expect("the spell cast");
    assert_eq!(spell.costs(), Castings::only(0));
    assert_eq!(g.s.object(card).zone(), Zone::Stack);
}

#[test]
fn a_card_drawn_first_in_its_owners_draw_step_is_revealed_and_cast_for_its_miracle_cost() {
    let mut g = setup(1);
    let (me, them) = (g.me, g.them);
    let card = g.on_top(them, MIRACLE.name);

    let question = to_miracle_question(&mut g);
    assert_eq!(question.player, them);
    assert_eq!(question.kind, DecisionKind::YesNo);
    assert_eq!(question.about, Bitboard::single(card));
    assert_eq!(g.s.turn().active(), them);
    assert!(!g.s.knows(me, card), "the other seat has not seen the card");

    g.pick(Opt::Yes);
    assert_eq!(g.s.turn().step(), TurnStep::Draw);
    assert!(g.s.zone(ZoneKey::Of(them, Zone::Hand)).contains(card));
    assert!(
        g.s.knows(me, card),
        "the card is revealed to the other seat"
    );

    // A sorcery is cast for {W} as the trigger resolves, in the draw step.
    cast_from_trigger(&mut g, card);
    assert_eq!(g.s.turn().step(), TurnStep::Draw);
    g.pass_both();
    assert_eq!(g.s.player(them).life(), 25);
    assert_eq!(g.s.object(card).zone(), Zone::Graveyard);
}

#[test]
fn a_card_drawn_first_on_the_opponents_turn_is_cast_for_its_miracle_cost() {
    let mut g = setup(1);
    let (me, them) = (g.me, g.them);
    let quick = g.give(me, QUICK_DRAW.name, Zone::Hand);
    let card = g.on_top(me, MIRACLE.name);
    g.main(them);
    // They pass, and the instant draws my first card this turn.
    g.choose(Choice(0));
    cast_and_pass(&mut g, quick);

    let question = g.decide();
    assert_eq!(question.prompt.purpose, Purpose::Miracle);
    assert_eq!(question.player, me);
    g.pick(Opt::Yes);
    assert!(g.s.knows(them, card));
    cast_from_trigger(&mut g, card);
    assert_eq!(g.s.turn().active(), them);
    g.pass_both();
    assert_eq!(g.s.player(me).life(), 25);
}

#[test]
fn a_card_drawn_second_or_put_into_the_hand_is_not_asked_about() {
    let mut g = setup(1);
    let (me, them) = (g.me, g.them);
    let first = g.give(me, QUICK_DRAW.name, Zone::Hand);

    // Put into the hand by an effect: no draw, so nothing is asked.
    let put = g.give(me, MIRACLE.name, Zone::Library);
    let into_hand = event::move_batch(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        Bitboard::single(put),
        Zone::Hand,
        Reason::Effect,
        Entry::default(),
    );
    into_hand.unwrap();
    assert_eq!(g.current().kind, DecisionKind::Priority);

    // The first card drawn is a land, and the second, the card with miracle, is not asked
    // about.
    g.on_top(me, LAND.name);
    cast_and_pass(&mut g, first);
    let card = g.on_top(me, MIRACLE.name);
    let second = g.give(me, QUICK_DRAW.name, Zone::Hand);
    cast_and_pass(&mut g, second);
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::Priority, "{d:?}");
    assert!(g.s.zone(ZoneKey::Of(me, Zone::Hand)).contains(card));
    assert!(g.s.stack().is_empty() && g.s.triggers().is_empty());
    assert!(!g.s.knows(them, card));
}

#[test]
fn a_card_not_revealed_stays_hidden_and_does_not_trigger() {
    let mut g = setup(1);
    let (me, them) = (g.me, g.them);
    let card = g.on_top(them, MIRACLE.name);
    to_miracle_question(&mut g);
    g.pick(Opt::No);
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::Priority);
    assert!(g.s.stack().is_empty() && g.s.triggers().is_empty());
    assert!(!g.s.knows(me, card));
}

#[test]
fn a_draw_of_three_asks_before_the_second_card_and_triggers_after_it_finishes() {
    let mut g = setup(1);
    let me = g.me;
    let spell = g.give(me, DRAW_THREE.name, Zone::Hand);
    let third = g.on_top(me, LAND.name);
    let second = g.on_top(me, LAND.name);
    let card = g.on_top(me, MIRACLE.name);
    cast_and_pass(&mut g, spell);

    let question = g.decide();
    assert_eq!(question.prompt.purpose, Purpose::Miracle);
    // The question comes as the first card is drawn, with the other two still in the library.
    let shown = crate::facade::view(&g.s, &g.t, &mut g.x);
    let hand = shown.zone(ZoneKey::Of(me, Zone::Hand));
    assert!(hand.contains(card));
    assert!(!hand.contains(second) && !hand.contains(third));

    g.pick(Opt::Yes);
    let hand = g.s.zone(ZoneKey::Of(me, Zone::Hand));
    assert!(hand.contains(card) && hand.contains(second) && hand.contains(third));
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
    cast_from_trigger(&mut g, card);
    g.pass_both();
    assert_eq!(g.s.player(me).life(), 25);
}

#[test]
fn a_card_the_drawing_effect_puts_back_is_not_cast() {
    let mut g = setup(1);
    let me = g.me;
    let ponder = g.give(me, PONDER.name, Zone::Hand);
    let added = g.s.add_mana(me, None, ManaColor::Blue, 1).unwrap();
    g.x.events.push(added);
    g.on_top(me, LAND.name);
    let card = g.on_top(me, MIRACLE.name);
    cast_and_pass(&mut g, ponder);
    assert_eq!(g.decide().prompt.purpose, Purpose::Miracle);
    g.pick(Opt::Yes);
    // Ponder puts the card back on top of the library.
    g.pick_object(card);
    assert_eq!(g.s.library(me).last(), Some(&card));

    // The trigger resolves with nothing to cast.
    g.current();
    assert_eq!(g.s.stack().len(), 1);
    g.pass_both();
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::Priority, "{d:?}");
    assert!(g.s.stack().is_empty());
    assert_eq!(g.s.object(card).zone(), Zone::Library);
}

#[test]
fn a_revealed_card_that_leaves_the_hand_before_the_trigger_resolves_is_not_cast() {
    let mut g = setup(1);
    let them = g.them;
    let card = g.on_top(them, MIRACLE.name);
    to_miracle_question(&mut g);
    g.pick(Opt::Yes);
    g.current();
    assert_eq!(g.s.stack().len(), 1);
    let discarded = event::move_batch(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        Bitboard::single(card),
        Zone::Graveyard,
        Reason::Discard,
        Entry::default(),
    );
    discarded.unwrap();
    g.pass_both();
    assert_eq!(g.current().kind, DecisionKind::Priority);
    assert!(g.s.stack().is_empty());
    assert_eq!(g.s.object(card).zone(), Zone::Graveyard);
    assert_eq!(g.s.player(them).life(), 20);
}

#[test]
fn a_cost_increase_applies_to_the_miracle_cost() {
    // {W} and {1} more cannot be paid with one land, which the rollout policy reads too.
    let mut g = setup(1);
    let them = g.them;
    g.give(them, TAX.name, Zone::Battlefield);
    let card = g.on_top(them, MIRACLE.name);
    to_miracle_question(&mut g);
    g.current();
    assert!(!miracle_payable(&g.s, &g.t, them, card));

    // With two lands it is cast, and both pay.
    let mut g = setup(2);
    g.give(them, TAX.name, Zone::Battlefield);
    let card = g.on_top(them, MIRACLE.name);
    to_miracle_question(&mut g);
    g.current();
    assert!(miracle_payable(&g.s, &g.t, them, card));
    g.pick(Opt::Yes);
    cast_from_trigger(&mut g, card);
    let lands: Vec<Slot> = (g.s.battlefield().iter().copied())
        .filter(|&slot| {
            g.s.controller(slot) == them && g.s.definition_name(&g.t, slot) == LAND.name
        })
        .collect();
    assert_eq!(lands.len(), 2);
    assert!(
        lands.iter().all(|&slot| g.s.object(slot).is_tapped()),
        "both lands paid {{W}} and {{1}}"
    );
}
