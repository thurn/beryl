// Generated from the card store by `just card header`: notes go below the end marker.
//! Nettlecyst {3}
//! Artifact — Equipment
//!
//! Living weapon (When this Equipment enters, create a 0/0 black Phyrexian Germ creature token,
//! then attach this to it.)
//! Equipped creature gets +1/+1 for each artifact and/or enchantment you control.
//! Equip {2}
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::{PHYREXIAN_GERM, living_weapon};

/// The artifacts and enchantments you control. `Filter::Types` matches a permanent with either
/// type, so an artifact enchantment is counted once.
static BONUS: Amount = Amount::Count(&permanents(Filter::All(&[
    Filter::Types(Types::ARTIFACT.union(Types::ENCHANTMENT)),
    yours(),
])));

pub static CARD: CardDef = Printed::Nettlecyst
    .abilities(&[
        living_weapon(),
        Ability::static_ability(&LayerSpec {
            affected: Objects::AttachedTo,
            condition: None,
            modifications: &[Modification::ModifyPtBy(&BONUS, &BONUS)],
        }),
        Ability::equip(mana("{2}")),
    ])
    .card()
    .creating(&[&PHYREXIAN_GERM]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tokens::PHYREXIAN_GERM_TOKEN as GERM;

    const CYST: &str = Card::Nettlecyst;

    pub const SCENARIOS: &[Scenario] = &[
        // The Germ is attached in the same resolution that creates it, so it is a 1/1 (Nettlecyst
        // is an artifact it counts) when state-based actions are checked, not a 0/0 that dies.
        Scenario::new("Nettlecyst's Germ survives as a 1/1")
            .hand(P0, &[CYST])
            .battlefield(P0, &[Card::Island; 3])
            .actions(&[
                ME.casts(CYST),
                Resolve,
                Resolve,
                ME.controls(CYST, 1),
                ME.token_pt(GERM, 1, 1),
            ]),
        // Enchanted Evening makes every permanent an enchantment, so Nettlecyst is both an artifact
        // and an enchantment and counts once: Enchanted Evening, three Islands, Nettlecyst and the Germ
        // make 6.
        Scenario::new("Nettlecyst counts an artifact enchantment once")
            .interaction(&[Card::EnchantedEvening])
            .hand(P0, &[CYST])
            .battlefield(
                P0,
                &[
                    Card::EnchantedEvening,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .actions(&[ME.casts(CYST), Resolve, Resolve, ME.token_pt(GERM, 6, 6)]),
        // Two Germs: the Equipment attaches to one, and the other is a 0/0 that dies.
        Scenario::new("Nettlecyst under Doubling Season attaches to one of two Germs")
            .interaction(&[Card::DoublingSeason])
            .hand(P0, &[CYST])
            .battlefield(
                P0,
                &[
                    Card::DoublingSeason,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.casts(CYST),
                Resolve,
                Resolve,
                ME.controls(GERM, 1),
                ME.token_pt(GERM, 2, 2),
            ]),
        // Equipping another creature leaves the Germ a 0/0, which dies.
        Scenario::new("Nettlecyst equips another creature and its Germ dies")
            .hand(P0, &[CYST])
            .battlefield(
                P0,
                &[Prop::Vanilla, Card::Island, Card::Island, Card::Island],
            )
            .library(P0, &[Card::Island])
            .actions(&[
                ME.casts(CYST),
                Resolve,
                Resolve,
                advance_to(1, TurnStep::PrecombatMain),
                ME.pt(Prop::Vanilla, 2, 1),
            ]),
        // Destroying the Germ leaves the Equipment on the battlefield.
        Scenario::new("Nettlecyst stays when its Germ is destroyed")
            .interaction(&[Card::LightningBolt])
            .hand(P0, &[CYST, Card::LightningBolt])
            .battlefield(
                P0,
                &[Card::Island, Card::Island, Card::Island, Card::Mountain],
            )
            .actions(&[
                ME.casts(CYST),
                Resolve,
                Resolve,
                ME.casts(Card::LightningBolt),
                ME.targets(GERM),
                Resolve,
                ME.controls(GERM, 0),
                ME.controls(CYST, 1),
            ]),
    ];
}
