//! Grim Monolith with Power Artifact attached: the Monolith taps for {C}{C}{C}, and Power
//! Artifact takes {2} off the {4} that untaps it, so each tap and untap nets {C}. The player
//! chooses how many times to repeat it.

use super::prelude::*;

pub static COMBO: ComboDef = ComboDef {
    card: Card::GrimMonolith,
    pieces: &[
        (Card::GrimMonolith, Zone::Battlefield),
        (Card::PowerArtifact, Zone::Battlefield),
    ],
    iteration: &[
        // The mana ability, which uses no stack, then the untap ability, which does.
        ComboStep::TapForMana {
            card: Card::GrimMonolith,
        },
        ComboStep::Activate {
            card: Card::GrimMonolith,
            ability: ObjectAbility::own(2),
        },
        ComboStep::Pass,
    ],
    answers: &[ComboAnswer {
        purpose: Purpose::Mana,
        pick: ComboPick::Default,
    }],
    outcome: ComboOutcome::Times {
        default: 100,
        max: 1_000_000,
    },
};
