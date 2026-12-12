//! Exquisite Blood and Sanguine Bond: whenever the human gains life, Sanguine Bond makes
//! the opponent lose that much, which Exquisite Blood answers by gaining the human that
//! much, which Sanguine Bond answers again. The loop starts from any life gain of the
//! human's, so it is offered while one of the two triggers is on the stack, and it ends
//! the game once the opponent's life runs out.

use super::prelude::*;

pub static COMBO: ComboDef = ComboDef {
    card: Card::ExquisiteBlood,
    pieces: &[
        (Card::ExquisiteBlood, Zone::Battlefield),
        (Card::SanguineBond, Zone::Battlefield),
    ],
    // Each pass resolves the trigger on top of the stack, which puts the next one there. With
    // an empty stack a pass changes the step, so the trial run fails and nothing is offered.
    iteration: &[ComboStep::Pass],
    answers: &[ComboAnswer {
        purpose: Purpose::Target,
        pick: ComboPick::Opponent,
    }],
    outcome: ComboOutcome::Win,
};
