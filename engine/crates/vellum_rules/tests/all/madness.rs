//! Madness ([CR 702.35a]): a card with madness discarded is exiled instead, and its owner may
//! cast it for its madness cost as the trigger that exile makes resolves, or it is put into
//! their graveyard. With test-only cards.
//!
//! [CR 702.35a]: https://yawgatog.com/resources/magic-rules/#R70235a

use vellum_card::prelude::{Ability, CardDef, Face, Types, discard, draw, gain_life, you};
use vellum_card::{
    Amount, CastingOption, Castings, Cost, CostPart, Effect, Filter, Players, Trigger, mana,
};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::card::Purpose;
use crate::facade::ids::Slot;
use crate::facade::state::{TurnStep, Zone, ZoneKey};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

/// {4}{W}{W} Sorcery: "You gain 5 life. Madness {W}". A sorcery, to show that its cast ignores
/// timing.
static MADNESS: CardDef = vellum_card::card(
    "Test Madness",
    &[Face {
        cost: mana("{4}{W}{W}"),
        types: Types::SORCERY,
        casting: &[CastingOption::Madness(mana("{W}"))],
        abilities: &[
            Ability::spell().effect(&gain_life(you(), 5)),
            Ability::madness(),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {0} Instant: "Draw a card, then discard a card."
static LOOT: CardDef = vellum_card::card(
    "Test Loot",
    &[Face {
        types: Types::INSTANT,
        abilities: &[
            Ability::spell().effect(&Effect::Sequence(&[draw(you(), 1), discard(you(), 1)]))
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {0} Instant: "Discard a card at random."
static RANDOM: CardDef = vellum_card::card(
    "Test Random Discard",
    &[Face {
        types: Types::INSTANT,
        abilities: &[
            Ability::spell().effect(&vellum_card::effect::build::discard_at_random(
                you(),
                Amount::Fixed(1),
            )),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {0} Artifact: "Discard a card: Draw a card."
static OUTLET: CardDef = vellum_card::card(
    "Test Discard Outlet",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::activated(Cost::of(mana("{0}"), &[CostPart::discard(Filter::Any)]))
                .effect(&draw(you(), 1)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {0} Enchantment: "Whenever a player discards a card, you gain 1 life."
static WATCHER: CardDef = vellum_card::card(
    "Test Discard Watcher",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::triggered(&Trigger::discards(Players::EachPlayer))
            .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &MADNESS, &LOOT, &RANDOM, &OUTLET, &WATCHER]);

const DECK: &Decklist = &[
    (30, "Test Land"),
    (4, "Test Madness"),
    (4, "Test Loot"),
    (2, "Test Random Discard"),
    (1, "Test Discard Outlet"),
    (1, "Test Discard Watcher"),
];

/// A game in which each player has `lands` untapped lands that tap for {W}.
fn setup(lands: usize) -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    assert!(g.t.can(Capability::CastResolutionTriggers));
    for player in [g.me, g.them] {
        for _ in 0..lands {
            g.give(player, LAND.name, Zone::Battlefield);
        }
    }
    g
}

/// `player` casts the loot in their hand, both players pass, and they discard `card` as it
/// resolves.
fn loot_away(g: &mut Game, loot: Slot, card: Slot) {
    g.pick(cast(loot));
    g.pass_both();
    let d = g.current();
    assert_eq!(d.prompt.purpose, Purpose::Discard, "{d:?}");
    g.pick_object(card);
}

/// Lets the madness trigger resolve and answers its question with `yes`.
fn resolve_trigger(g: &mut Game, card: Slot, yes: bool) {
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::Priority, "{d:?}");
    assert_eq!(g.s.stack().len(), 1, "the madness trigger waits alone");
    g.pass_both();
    let question = g.current();
    assert_eq!(question.prompt.purpose, Purpose::Madness, "{question:?}");
    assert_eq!(question.kind, DecisionKind::YesNo);
    assert!(question.about.contains(card));
    g.pick(if yes { Opt::Yes } else { Opt::No });
}

#[test]
fn a_card_discarded_by_an_effect_is_exiled_and_cast_for_its_madness_cost() {
    let mut g = setup(1);
    let (me, them) = (g.me, g.them);
    let card = g.give(me, MADNESS.name, Zone::Hand);
    let loot = g.give(me, LOOT.name, Zone::Hand);
    loot_away(&mut g, loot, card);
    assert_eq!(g.s.object(card).zone(), Zone::Exile);
    assert!(g.s.knows(them, card), "a card in exile is public");

    resolve_trigger(&mut g, card, true);
    let spell = g.s.stack().last().expect("the spell cast");
    assert_eq!(
        spell.costs(),
        Castings::only(0),
        "cast for its madness cost"
    );
    assert_eq!(g.s.object(card).zone(), Zone::Stack);
    g.pass_both();
    assert_eq!(g.s.player(me).life(), 25);
    assert_eq!(g.s.object(card).zone(), Zone::Graveyard);
}

#[test]
fn declining_the_cast_puts_the_card_into_its_owners_graveyard() {
    let mut g = setup(1);
    let me = g.me;
    let card = g.give(me, MADNESS.name, Zone::Hand);
    let loot = g.give(me, LOOT.name, Zone::Hand);
    loot_away(&mut g, loot, card);
    resolve_trigger(&mut g, card, false);
    assert_eq!(g.s.object(card).zone(), Zone::Graveyard);
    assert_eq!(g.s.player(me).life(), 20);
}

#[test]
fn a_card_whose_madness_cost_cant_be_paid_goes_to_the_graveyard_without_a_question() {
    let mut g = setup(0);
    let me = g.me;
    let card = g.give(me, MADNESS.name, Zone::Hand);
    let loot = g.give(me, LOOT.name, Zone::Hand);
    loot_away(&mut g, loot, card);
    assert_eq!(g.s.object(card).zone(), Zone::Exile);
    g.pass_both();
    assert_eq!(g.s.object(card).zone(), Zone::Graveyard);
    let d = g.current();
    assert_eq!(
        d.kind,
        DecisionKind::Priority,
        "no question was asked: {d:?}"
    );
}

#[test]
fn a_sorcery_with_madness_is_cast_during_the_opponents_turn() {
    let mut g = setup(1);
    let (me, them) = (g.me, g.them);
    let card = g.give(me, MADNESS.name, Zone::Hand);
    let loot = g.give(me, LOOT.name, Zone::Hand);
    g.main(them);
    // They pass, and I loot in their main phase.
    g.choose(Choice(0));
    loot_away(&mut g, loot, card);
    resolve_trigger(&mut g, card, true);
    assert_eq!(g.s.turn().active(), them);
    g.pass_both();
    assert_eq!(g.s.player(me).life(), 25);
}

#[test]
fn the_opponent_may_respond_to_the_madness_trigger() {
    let mut g = setup(1);
    let (me, them) = (g.me, g.them);
    let card = g.give(me, MADNESS.name, Zone::Hand);
    let loot = g.give(me, LOOT.name, Zone::Hand);
    let response = g.give(them, LOOT.name, Zone::Hand);
    loot_away(&mut g, loot, card);
    // I pass with the trigger on the stack, and they may cast a spell in response.
    g.choose(Choice(0));
    let d = g.current();
    assert_eq!(d.player, them);
    assert!(g.offers_cast(response));
}

#[test]
fn a_card_discarded_to_pay_a_cost_is_exiled_and_triggers() {
    let mut g = setup(1);
    let me = g.me;
    let card = g.give(me, MADNESS.name, Zone::Hand);
    let outlet = g.give(me, OUTLET.name, Zone::Battlefield);
    let d = g.current();
    let activate = (0..d.len())
        .map(|i| Choice(i as u16))
        .find(|&c| matches!(d.candidates.option(c), Some(Opt::Activate { slot, .. }) if slot == outlet))
        .expect("the outlet's ability is offered");
    g.choose(activate);
    // The only card in hand pays the cost.
    assert_eq!(g.s.object(card).zone(), Zone::Exile);
    // The madness trigger waits above the outlet's ability.
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::Priority, "{d:?}");
    assert_eq!(g.s.stack().len(), 2);
    g.pass_both();
    let question = g.current();
    assert_eq!(question.prompt.purpose, Purpose::Madness);
}

#[test]
fn a_card_discarded_at_random_is_exiled_and_triggers() {
    let mut g = setup(1);
    let me = g.me;
    let card = g.give(me, MADNESS.name, Zone::Hand);
    let random = g.give(me, RANDOM.name, Zone::Hand);
    g.pick(cast(random));
    g.pass_both();
    // The madness card is the only card in hand.
    assert_eq!(g.s.object(card).zone(), Zone::Exile);
    resolve_trigger(&mut g, card, true);
    g.pass_both();
    assert_eq!(g.s.player(me).life(), 25);
}

#[test]
fn a_discard_into_exile_is_still_a_discard() {
    let mut g = setup(1);
    let me = g.me;
    g.give(me, WATCHER.name, Zone::Battlefield);
    let card = g.give(me, MADNESS.name, Zone::Hand);
    let loot = g.give(me, LOOT.name, Zone::Hand);
    loot_away(&mut g, loot, card);
    assert_eq!(g.s.object(card).zone(), Zone::Exile);
    // The watcher's trigger and madness's both wait for me to order them.
    let d = g.current();
    assert_eq!(
        d.kind,
        DecisionKind::TriggerOrder,
        "the discard trigger saw the discard: {d:?}"
    );
    assert_eq!(d.len(), 2);
}

#[test]
fn a_card_discarded_to_hand_size_in_cleanup_is_exiled_and_triggers() {
    let mut g = setup(1);
    let me = g.me;
    let card = g.give(me, MADNESS.name, Zone::Hand);
    while g.s.zone(ZoneKey::Of(me, Zone::Hand)).count() < 8 {
        g.give(me, LAND.name, Zone::Hand);
    }
    g.at(me, TurnStep::End);
    g.pass_both();
    let d = g.current();
    assert_eq!(d.prompt.purpose, Purpose::Cleanup, "{d:?}");
    g.pick_object(card);
    assert_eq!(g.s.object(card).zone(), Zone::Exile);
    // See CR 514.3a: a trigger in the cleanup step gives the players priority.
    resolve_trigger(&mut g, card, true);
    g.pass_both();
    assert_eq!(g.s.player(me).life(), 25);
}
