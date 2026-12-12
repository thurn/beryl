// Generated from the card store by `just card header`: notes go below the end marker.
//! Warrior's Sword {3}{R}
//! Artifact — Equipment
//!
//! Job select (When this Equipment enters, create a 1/1 colorless Hero creature token, then attach
//! this to it.)
//! Equipped creature gets +3/+2 and is a Warrior in addition to its other types.
//! Equip {5} ({5}: Attach to target creature you control. Equip only as a sorcery.)
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::{HERO, job_select};

pub static CARD: CardDef = Printed::WarriorsSword
    .abilities(&[
        job_select(),
        Ability::static_ability(&LayerSpec {
            affected: Objects::AttachedTo,
            condition: None,
            modifications: &[
                Modification::ModifyPt(3, 2),
                Modification::AddSubtype(Subtype::Warrior),
            ],
        }),
        Ability::equip(mana("{5}")),
    ])
    .card()
    .creating(&[&HERO]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    use crate::tokens::HERO_TOKEN as HERO;

    const SWORD: &str = Card::WarriorsSword;

    pub const SCENARIOS: &[Scenario] = &[
        // The Hero is a 1/1 until the Sword is attached to it: 4/3, and a Warrior as well.
        Scenario::new("Warrior's Sword arrives with a Hero Warrior it is attached to")
            .hand(P0, &[SWORD])
            .battlefield(P0, &[Card::Mountain; 4])
            .actions(&[
                ME.casts(SWORD),
                Resolve,
                Resolve,
                ME.controls(HERO, 1),
                ME.token_pt(HERO, 4, 3),
                ME.has_subtype(HERO, Subtype::Hero, true),
                ME.has_subtype(HERO, Subtype::Warrior, true),
            ]),
    ];
}
