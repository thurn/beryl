//! The prompts of the filmed M6 mechanics, in Arena's words (the messages cite each
//! recording): connive's discard, modular's question, the play of a hidden card and
//! landcycling's search.

use super::*;
use vellum_cards::names;
use vellum_cards::props::Prop;
use vellum_scenario::prelude::{
    CounterKind, DecisionKind, ME, P0, P1, Permanent, Resolve, Scenario, THEM, TurnStep, Zone,
    advance_to,
};

/// Ledger Shredder connives after dying to the second of three Lightning Bolts.
const CONNIVE: Scenario = Scenario::new("Ledger Shredder connives for the second spell")
    .interaction(&[names::LIGHTNING_BOLT])
    .at(2, P1, TurnStep::PrecombatMain)
    .battlefield(P0, &[names::LEDGER_SHREDDER])
    .hand(P0, &[Prop::Vanilla])
    .library(P0, &[names::ISLAND, names::ISLAND])
    .battlefield(P1, &[names::MOUNTAIN; 3])
    .hand(P1, &[names::LIGHTNING_BOLT; 3])
    .library(P1, &[names::ISLAND, names::ISLAND])
    .actions(&[
        THEM.casts(names::LIGHTNING_BOLT),
        THEM.targets_player(ME),
        Resolve,
        THEM.casts(names::LIGHTNING_BOLT),
        THEM.targets_player(ME),
        THEM.casts(names::LIGHTNING_BOLT),
        THEM.targets(names::LEDGER_SHREDDER),
        Resolve,
        ME.has(Zone::Graveyard, names::LEDGER_SHREDDER, 1),
        Resolve,
        ME.picks(Prop::Vanilla),
    ]);

/// Arcbound Ravager sacrifices itself, and its dies trigger asks about its counter.
const MODULAR: Scenario = Scenario::new("Arcbound Ravager's modular asks")
    .interaction(&[names::MYR_RETRIEVER])
    .battlefield(P0, &[names::MYR_RETRIEVER])
    .permanents(
        P0,
        &[Permanent::new(names::ARCBOUND_RAVAGER).counters(CounterKind::PlusOne, 1)],
    )
    .actions(&[
        ME.activates(names::ARCBOUND_RAVAGER, 0),
        ME.picks(names::ARCBOUND_RAVAGER),
        ME.has(Zone::Graveyard, names::ARCBOUND_RAVAGER, 1),
        Resolve,
        ME.yes(),
    ]);

/// Shelldock Isle hides a land and, in its controller's next turn, offers to play it.
const HIDEAWAY: Scenario = Scenario::new("Shelldock Isle offers the hidden land")
    .hand(P0, &[names::SHELLDOCK_ISLE])
    .battlefield(P0, &[names::ISLAND])
    .library(
        P0,
        &[
            names::ISLAND,
            names::PLAINS,
            names::PLAINS,
            names::PLAINS,
            names::PLAINS,
            names::PLAINS,
        ],
    )
    .library(P1, &[names::PLAINS; 20])
    .actions(&[
        ME.plays(names::SHELLDOCK_ISLE),
        Resolve,
        ME.picks(names::ISLAND),
        advance_to(3, TurnStep::PrecombatMain),
        ME.activates(names::SHELLDOCK_ISLE, 3),
        Resolve,
        ME.chooses(DecisionKind::CastOffer, names::ISLAND),
    ]);

/// Generous Ent forestcycles and searches its library.
const LANDCYCLING: Scenario = Scenario::new("Generous Ent forestcycles")
    .hand(P0, &[names::GENEROUS_ENT])
    .battlefield(P0, &[names::ISLAND])
    .library(P0, &[names::ISLAND, names::FOREST, names::PLAINS])
    .library(P1, &[names::PLAINS])
    .actions(&[
        ME.activates(names::GENEROUS_ENT, 1),
        Resolve,
        ME.picks_up_to(names::FOREST),
    ]);

/// What `scenario` asks with `purpose`, each as its title, then its subtitle.
fn said(scenario: &Scenario, purpose: Purpose) -> Vec<(String, String)> {
    let mut seen = Vec::new();
    for (decision, _) in asked_in(std::slice::from_ref(scenario)) {
        if decision.prompt.is(purpose) {
            let words = (
                english(&decision.prompt.title),
                english(&decision.prompt.subtitle),
            );
            if !seen.contains(&words) {
                seen.push(words);
            }
        }
    }
    seen
}

#[test]
fn a_connive_discard_says_what_a_nonland_card_gets() {
    // `_IBqPx0gcag` 7:59.5.
    assert_eq!(
        said(&CONNIVE, Purpose::Discard),
        [(
            "Discard a card. (If you discard a nonland card, put a +1/+1 counter on the \
             conniving creature.)"
                .to_owned(),
            String::new()
        )]
    );
}

#[test]
fn modular_asks_to_put_its_counters_on_a_creature() {
    // `fCpA9w_6hI0` 3:40.5.
    assert_eq!(
        said(&MODULAR, Purpose::May),
        [(
            "(Arcbound Ravager) Put +1/+1 counters on target creature?".to_owned(),
            String::new()
        )]
    );
}

#[test]
fn the_play_of_a_hidden_card_is_offered_as_arena_offers_it() {
    // `SN9QFe2kM4Y` 28:26.0, `jD7VqaT8VC8` 41:50.0.
    assert_eq!(
        said(&HIDEAWAY, Purpose::CastOffer),
        [(
            "Select Card to Cast".to_owned(),
            "Play the exiled card without paying its mana cost?".to_owned()
        )]
    );
}

#[test]
fn landcycling_searches_for_the_land_type() {
    // `krskVfn2v5Q` 41:43.0.
    assert_eq!(
        said(&LANDCYCLING, Purpose::Search),
        [(
            "Choose Up To One".to_owned(),
            "(Generous Ent) Search for a Forest card.".to_owned()
        )]
    );
}
