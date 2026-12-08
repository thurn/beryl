// Generated from the card store by `just card header`: notes go below the end marker.
//! Fyndhorn Elves {G}
//! Creature — Elf Druid, 1/1
//!
//! {T}: Add {G}.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::FyndhornElves
    .abilities(&[Ability::tap_for_mana(ManaSet::one(ManaColor::Green))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ELF: &str = Card::FyndhornElves;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("Fyndhorn Elves pays for a spell on its controller's next turn")
                .battlefield(P0, &[Card::Forest])
                .hand(P0, &[ELF, ELF, Prop::GreenCreature])
                .actions(&[
                    ME.casts(ELF),
                    Resolve,
                    ME.controls(ELF, 1),
                    ME.tapped(ELF, 0),
                    // The Forest paid for the first Elf. The second could be cast only if the new Elf could tap.
                    Action::assert(Assertion::CastAvailable {
                        player: P0,
                        zone: Zone::Hand,
                        card: ELF,
                        available: false,
                    }),
                    advance_to(3, TurnStep::PrecombatMain),
                    ME.casts(Prop::GreenCreature),
                    Resolve,
                    ME.controls(Prop::GreenCreature, 1),
                    ME.tapped(ELF, 1),
                ]),
        ];
}
