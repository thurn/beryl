//! What a spell on the stack says of the costs it was cast with, which its printed text does
//! not: an overloaded Damn destroys each creature, not its target
//! ([CR 702.96a](https://yawgatog.com/resources/magic-rules/#R70296a)): "If you chose to pay
//! this spell's overload cost, change its text by replacing all instances of the word 'target'
//! with the word 'each.'"

use crate::common::fixtures::{DAMN_NORMAL_CAST, DAMN_OVERLOADED};
use vellum_cards::CARDS;
use vellum_engine::{Observation, Seat};
use vellum_session::StopsSetting;
use vellum_session::protocol::{Moment, PaidCost, StackItem, player_view};

/// The costs each player sees on the stack at the scenario's decisions.
fn paid(scenario: &vellum_scenario::Scenario) -> Vec<Vec<PaidCost>> {
    let mut seen = Vec::new();
    vellum_scenario::visit(&CARDS, scenario, |t, s, _| {
        for viewer in [Seat::P0, Seat::P1] {
            let view = player_view(
                t,
                Observation::new(s, viewer),
                Moment::Thinking {
                    resolving: None,
                    decision: None,
                },
                StopsSetting::SMART,
                &[],
            );
            if let Some(StackItem::Spell { paid, .. }) = view.stack.last() {
                seen.push(paid.clone());
            }
        }
    })
    .unwrap_or_else(|e| panic!("{e}"));
    seen
}

#[test]
fn an_overloaded_spell_on_the_stack_says_so_to_both_players() {
    let seen = paid(DAMN_OVERLOADED);
    assert!(!seen.is_empty(), "Damn is seen on the stack");
    assert!(seen.iter().all(|p| p == &[PaidCost::Overload]), "{seen:?}");
}

#[test]
fn a_spell_cast_for_its_mana_cost_names_no_cost() {
    let seen = paid(DAMN_NORMAL_CAST);
    assert!(!seen.is_empty(), "Damn is seen on the stack");
    assert!(seen.iter().all(Vec::is_empty), "{seen:?}");
}

#[test]
fn a_double_kicked_spell_shows_one_kicker_badge_on_the_stack() {
    let both = vellum_cards::library::casting::DUAL_KICKER
        .last()
        .expect("both-kickers scenario");
    let seen = paid(both);
    assert!(
        !seen.is_empty(),
        "Thornscape Battlemage is seen on the stack"
    );
    assert!(
        seen.iter().all(|p| p == &[PaidCost::Kicker]),
        "duplicate kicker badges on stack: {seen:?}"
    );
}

#[test]
fn a_replicated_spell_shows_the_paid_option_to_both_players() {
    let seen = paid(&vellum_cards::library::casting::REPLICATE[0]);
    assert!(
        seen.as_chunks::<2>()
            .0
            .iter()
            .any(|both| both.iter().all(|costs| costs == &[PaidCost::Replicate])),
        "neither view reported the paid replicate option: {seen:?}"
    );
}
