// Generated from the card store by `just card header`: notes go below the end marker.
//! Venerable Kumo {4}{G}
//! Creature — Spirit, 2/3
//!
//! Reach (This creature can block creatures with flying.)
//! Soulshift 4 (When this creature dies, you may return target Spirit card with mana value 4 or
//! less from your graveyard to your hand.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::VenerableKumo
    .keywords(Keywords::REACH)
    .abilities(&[Ability::soulshift(4)])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    // CR 702.46a lets soulshift return only a Spirit card with mana value 4 or less.
    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Soulshift 4 returns the Spirit of mana value 4, not the one of 5")
            .interaction(&[Card::Damn, Card::KamiOfOldStone, Card::RagingPoltergeist])
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::VenerableKumo])
            .graveyard(P0, &[Card::KamiOfOldStone, Card::RagingPoltergeist])
            .hand(P0, &[Card::Damn])
            .actions(&[
                ME.casts(Card::Damn),
                Resolve,
                Resolve,
                ME.yes(),
                ME.has(Zone::Hand, Card::KamiOfOldStone, 1),
                ME.has(Zone::Graveyard, Card::RagingPoltergeist, 1),
            ]),
        Scenario::new("Declining soulshift leaves the Spirit in the graveyard")
            .interaction(&[Card::Damn, Card::KamiOfOldStone])
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::VenerableKumo])
            .graveyard(P0, &[Card::KamiOfOldStone])
            .hand(P0, &[Card::Damn])
            .actions(&[
                ME.casts(Card::Damn),
                Resolve,
                Resolve,
                ME.no(),
                ME.has(Zone::Hand, Card::KamiOfOldStone, 0),
                ME.has(Zone::Graveyard, Card::KamiOfOldStone, 1),
            ]),
        // CR 702.46a soulshift triggers when the creature dies, not when it leaves the
        // battlefield some other way.
        Scenario::new("Soulshift does not trigger when the creature returns to hand")
            .interaction(&[Card::KamiOfOldStone])
            .battlefield(P0, &[Card::Island, Card::Island, Card::Island])
            .hand(P0, &[Prop::Removal])
            .battlefield(P1, &[Card::VenerableKumo])
            .graveyard(P1, &[Card::KamiOfOldStone])
            .actions(&[
                ME.casts(Prop::Removal),
                Resolve,
                THEM.has(Zone::Hand, Card::VenerableKumo, 1),
                stack(0),
                THEM.has(Zone::Graveyard, Card::KamiOfOldStone, 1),
            ]),
    ];
}
