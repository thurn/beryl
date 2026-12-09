//! Designations that move between players, such as the monarch, as both seats see their
//! scripts.

use common::scripts;
use vellum_cards::names;
use vellum_cards::props::Prop;
use vellum_scenario::prelude::{
    DecisionKind, ME, P0, P1, Resolve, Scenario, THEM, TurnStep, advance_to, stack,
};

use crate::common;

/// The first player casts Palace Jailer, exiles the second player's creature and becomes the
/// monarch. The second player's flier then deals them combat damage, which makes the second
/// player the monarch and so returns the exiled creature.
const MONARCH_TAKEN_IN_COMBAT: &Scenario =
    &Scenario::new("A creature that deals combat damage to the monarch takes the monarch")
        .hand(P0, &[names::PALACE_JAILER])
        .battlefield(P0, &[names::PLAINS; 4])
        .battlefield(P1, &[Prop::Vanilla, Prop::Flier])
        .library(P0, &[names::PLAINS; 4])
        .library(P1, &[names::PLAINS; 4])
        .actions(&[
            ME.casts(names::PALACE_JAILER),
            Resolve,
            ME.chooses(DecisionKind::TriggerOrder, names::PALACE_JAILER),
            ME.targets(Prop::Vanilla),
            Resolve,
            Resolve,
            THEM.controls(Prop::Vanilla, 0),
            advance_to(1, TurnStep::End),
            Resolve,
            advance_to(2, TurnStep::BeginningOfCombat),
            THEM.passes(),
            THEM.attacks_with(Prop::Flier),
            advance_to(2, TurnStep::EndOfCombat),
            stack(0),
            THEM.controls(Prop::Vanilla, 1),
        ]);

/// Arena moves the monarch's badge to its new holder as the ability that makes them the monarch
/// resolves, before anything after it happens (`gIhJjyoJ0_M` 38:23.95). So a script sets both
/// players' designations while the monarch's combat-damage trigger resolves, before Palace
/// Jailer's trigger that returns the exiled creature goes on the stack.
#[test]
fn the_monarch_moves_while_the_trigger_that_moves_it_resolves() {
    let scripts = scripts(MONARCH_TAKEN_IN_COMBAT);
    let (n, [first, second]) = (scripts.iter().enumerate())
        .find(|(_, [first, _])| {
            (first.lines()).any(|line| line.starts_with("strike ") && line.contains(" > you "))
        })
        .expect("a script in which the flier deals the first player combat damage");
    for (seat, script, monarch) in [
        ("first", first, "set opponent designations monarch"),
        ("second", second, "set you designations monarch"),
    ] {
        let lines: Vec<&str> = script.lines().collect();
        let at = |wanted: &dyn Fn(&str) -> bool, what: &str| {
            (lines.iter().position(|line| wanted(line)))
                .unwrap_or_else(|| panic!("script {n}, {seat} seat, has {what}:\n{script}"))
        };
        let emerges = at(
            &|line| line.starts_with("emerge ") && line.contains("(The Monarch, triggered)"),
            "the monarch's trigger",
        );
        let moves = at(&|line| line.contains(monarch), monarch);
        let returns = at(
            &|line| line.starts_with("emerge ") && line.contains("(Palace Jailer, triggered)"),
            "the Jailer's return trigger",
        );
        assert!(
            emerges < moves && moves < returns,
            "script {n}, {seat} seat, moves the monarch as its trigger resolves:\n{script}"
        );
    }
}
