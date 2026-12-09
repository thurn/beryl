//! Matches triggers that wait for a step or phase to begin.
//!
//! Implements: none. See CR 500.6 for when these abilities trigger.

use vellum_kernel::listener::StepTrigger;

use crate::state::TurnStep;

/// Whether a trigger waiting for the beginning of a step or phase waits for `step` (see [CR 500.6]):
/// "When a phase or step begins, any abilities that trigger 'at the beginning of' that phase or
/// step trigger."
///
/// [CR 500.6]: https://yawgatog.com/resources/magic-rules/#R5006
pub(in crate::stack) fn begins(
    event: StepTrigger,
    step: TurnStep,
    first: impl FnOnce() -> bool,
) -> bool {
    match event {
        StepTrigger::Step(at) => at == step,
        StepTrigger::FirstStep(at) => at == step && first(),
        // see CR 505.1: "There are two main phases in a turn."
        StepTrigger::MainPhase => {
            matches!(step, TurnStep::PrecombatMain | TurnStep::PostcombatMain)
        }
    }
}
