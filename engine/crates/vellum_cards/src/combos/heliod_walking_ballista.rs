//! Walking Ballista with lifelink, under Heliod, Sun-Crowned: removing a counter pings the
//! opponent, the damage gains its controller life, and Heliod's trigger puts a counter back on
//! Ballista, so each iteration costs the opponent 1 life and nothing else. The player gives
//! Ballista lifelink by hand first (Heliod's `{1}{W}` ability), which lasts the turn.

use super::prelude::*;

pub static COMBO: ComboDef = ComboDef {
    card: Card::WalkingBallista,
    pieces: &[
        (Card::HeliodSunCrowned, Zone::Battlefield),
        (Card::WalkingBallista, Zone::Battlefield),
    ],
    iteration: &[
        // Ballista's third ability: "Remove a +1/+1 counter from this creature: It deals 1
        // damage to any target."
        ComboStep::Activate {
            card: Card::WalkingBallista,
            ability: ObjectAbility::own(2),
        },
        // The damage resolves, then Heliod's life gain trigger.
        ComboStep::Pass,
        ComboStep::Pass,
    ],
    answers: &[
        ComboAnswer {
            purpose: Purpose::Target,
            pick: ComboPick::Opponent,
        },
        ComboAnswer {
            purpose: Purpose::Target,
            pick: ComboPick::Named(Card::WalkingBallista),
        },
    ],
    outcome: ComboOutcome::Win,
};
