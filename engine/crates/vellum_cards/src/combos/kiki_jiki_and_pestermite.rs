//! Kiki-Jiki, Mirror Breaker copying Pestermite: each hasty copy's enters trigger untaps
//! Kiki-Jiki, which then copies Pestermite again. Every iteration adds one hasty Pestermite
//! token (sacrificed at the next end step), so the player chooses how many to make.

use super::prelude::*;

pub static COMBO: ComboDef = ComboDef {
    card: Card::KikiJikiMirrorBreaker,
    pieces: &[
        (Card::KikiJikiMirrorBreaker, Zone::Battlefield),
        (Card::Pestermite, Zone::Battlefield),
    ],
    iteration: &[
        ComboStep::Activate {
            card: Card::KikiJikiMirrorBreaker,
            ability: ObjectAbility::own(0),
        },
        // Kiki-Jiki's ability resolves and creates the token.
        ComboStep::Pass,
        // The token's enters trigger resolves.
        ComboStep::Pass,
    ],
    answers: &[
        // The trigger's target, listed first: Kiki-Jiki is not a legal target of its own
        // ability (it is legendary), so this matches only the token's trigger.
        ComboAnswer {
            purpose: Purpose::Target,
            pick: ComboPick::Named(Card::KikiJikiMirrorBreaker),
        },
        ComboAnswer {
            purpose: Purpose::Target,
            pick: ComboPick::Named(Card::Pestermite),
        },
        ComboAnswer {
            purpose: Purpose::May,
            pick: ComboPick::Yes,
        },
    ],
    outcome: ComboOutcome::Times {
        default: 1000,
        max: 1_000_000,
    },
};
