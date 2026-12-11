//! Acererak the Archlich cast again and again for free, with Aluren or Omniscience on the
//! battlefield: each cast returns Acererak to its owner's hand and ventures into the dungeon.
//! Lost Mine of Phandelver's Dark Pool drains each opponent for 1, and its Temple of Dumathoin
//! draws a card as the dungeon is completed, so the loop wins once the opponents' life runs out
//! and loses if the library runs out first.

use super::prelude::*;

pub static COMBO: ComboDef = ComboDef {
    card: Card::AcererakTheArchlich,
    pieces: &[(Card::AcererakTheArchlich, Zone::Hand)],
    iteration: &[
        ComboStep::Cast {
            card: Card::AcererakTheArchlich,
            costs: Castings::FREE,
        },
        // Acererak, then its enter trigger, then the room's ability.
        ComboStep::Pass,
        ComboStep::Pass,
        ComboStep::Pass,
    ],
    answers: &[
        ComboAnswer {
            purpose: Purpose::Dungeon,
            pick: ComboPick::Named(Card::LostMineOfPhandelver),
        },
        ComboAnswer {
            purpose: Purpose::Room,
            pick: ComboPick::Named("Mine Tunnels"),
        },
        ComboAnswer {
            purpose: Purpose::Room,
            pick: ComboPick::Named("Dark Pool"),
        },
        ComboAnswer {
            purpose: Purpose::Scry,
            pick: ComboPick::Default,
        },
    ],
    outcome: ComboOutcome::Win,
};
