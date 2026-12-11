// Generated from the card store by `just card header`: notes go below the end marker.
//! Warren-Scourge Elf {1}{G}
//! Creature — Elf Warrior, 1/1
//!
//! Protection from Goblins
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WarrenScourgeElf
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: this(),
        condition: None,
        modifications: &[Modification::AddProtection(Protection::From(
            SourceClass::Subtype(Subtype::Goblin),
        ))],
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SCOURGE: &str = Card::WarrenScourgeElf;

    pub const SCENARIOS: &[Scenario] = &[
        // A Goblin can't block it (CR 702.16f), so its attack is unblocked.
        Scenario::new("A Goblin can't block Warren-Scourge Elf")
            .interaction(&[Card::RagingGoblin])
            .battlefield(P0, &[SCOURGE])
            .battlefield(P1, &[Card::RagingGoblin])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(SCOURGE),
                THEM.life(19),
                THEM.controls(Card::RagingGoblin, 1),
            ]),
    ];
}
