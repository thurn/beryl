//! Exalted ([CR 702.83](https://yawgatog.com/resources/magic-rules/#R70283)), on Noble
//! Hierarch.

use vellum_engine::{DecisionKind, TurnStep};
use vellum_scenario::{P0, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, advance_to, stack};

use crate::names;

/// A 0/1 with exalted.
pub const HIERARCH: &str = names::NOBLE_HIERARCH;
/// A 2/2 without exalted.
const BEARS: &str = names::BALDUVIAN_BEARS;
/// A 1/3 with mobilize 2, which puts two 1/1 tokens onto the battlefield attacking.
const VOICE: &str = names::VOICE_OF_VICTORY;

/// Balduvian Bears attacks alone beside Noble Hierarch: exalted makes it a 3/3, which deals 3,
/// and it is a 2/2 again on the opponent's turn. On the next turn the Bears and the Hierarch
/// attack together, so neither attacks alone and nothing triggers. A Hierarch that attacks
/// alone beside another gets both exalted triggers, its own included. Voice of Victory attacks
/// alone and its mobilize tokens enter attacking: they were never declared, so exalted still
/// pumps the Voice.
pub const SCENARIOS: &[Scenario] = &[
    Scenario::new("Exalted pumps a creature that attacks alone until end of turn")
        .battlefield(P0, &[HIERARCH, BEARS])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(BEARS),
            ME.done_attacking(),
            advance_to(1, TurnStep::DeclareAttackers),
            stack(1),
            Resolve,
            ME.pt(BEARS, 3, 3),
            advance_to(1, TurnStep::PostcombatMain),
            THEM.life(17),
            advance_to(2, TurnStep::Upkeep),
            ME.pt(BEARS, 2, 2),
            advance_to(3, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(BEARS),
            ME.attacks_with(HIERARCH),
            advance_to(3, TurnStep::DeclareAttackers),
            stack(0),
            ME.pt(BEARS, 2, 2),
            advance_to(3, TurnStep::PostcombatMain),
            THEM.life(15),
        ]),
    Scenario::new("Each exalted ability triggers, including the attacker's own")
        .battlefield(P0, &[HIERARCH, HIERARCH])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(HIERARCH),
            ME.done_attacking(),
            ME.chooses(DecisionKind::TriggerOrder, HIERARCH),
            stack(2),
            Resolve,
            Resolve,
            ME.attacking(HIERARCH, 1),
            advance_to(1, TurnStep::PostcombatMain),
            THEM.life(18),
        ]),
    Scenario::new("Tokens put onto the battlefield attacking do not stop exalted")
        .interaction(&[VOICE])
        .battlefield(P0, &[HIERARCH, VOICE])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(VOICE),
            ME.done_attacking(),
            ME.chooses(DecisionKind::TriggerOrder, HIERARCH),
            stack(2),
            Resolve,
            Resolve,
            ME.pt(VOICE, 2, 4),
            advance_to(1, TurnStep::PostcombatMain),
            THEM.life(16),
        ]),
];
