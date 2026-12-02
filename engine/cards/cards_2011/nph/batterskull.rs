// Generated from the card store by `just card header`: notes go below the end marker.
//! Batterskull {5}
//! Artifact — Equipment
//!
//! Living weapon (When this Equipment enters, create a 0/0 black Phyrexian Germ creature token,
//! then attach this to it.)
//! Equipped creature gets +4/+4 and has vigilance and lifelink.
//! {3}: Return this Equipment to its owner's hand.
//! Equip {5}
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::{PHYREXIAN_GERM, living_weapon};

pub static CARD: CardDef = Printed::Batterskull
    .abilities(&[
        living_weapon(),
        Ability::static_ability(&LayerSpec {
            affected: Objects::AttachedTo,
            condition: None,
            modifications: &[
                Modification::ModifyPt(4, 4),
                Modification::AddKeywords(Keywords::VIGILANCE.union(Keywords::LIFELINK)),
            ],
        }),
        Ability::activated(Cost::mana(mana("{3}"))).effect(&return_to_hand(this())),
        Ability::equip(mana("{5}")),
    ])
    .card()
    .creating(&[&PHYREXIAN_GERM]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tokens::PHYREXIAN_GERM_TOKEN as GERM;

    const SKULL: &str = Card::Batterskull;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Batterskull arrives with a Germ it is attached to")
            .hand(P0, &[SKULL])
            .battlefield(P0, &[Card::Island; 5])
            .actions(&[
                ME.casts(SKULL),
                Resolve,
                Resolve,
                ME.controls(SKULL, 1),
                ME.controls(GERM, 1),
                ME.token_pt(GERM, 4, 4),
                THEM.controls(GERM, 0),
            ]),
        // One Germ enters, not two, so Soul Warden triggers once.
        Scenario::new("Batterskull creates one Germ")
            .interaction(&[Card::SoulWarden])
            .hand(P0, &[SKULL])
            .battlefield(
                P0,
                &[
                    Card::SoulWarden,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .actions(&[ME.casts(SKULL), Resolve, Resolve, Resolve, ME.life(21)]),
        // The Equipment attaches to one Germ and the other, a 0/0, dies. The two Germs are
        // identical tokens, so which of them is equipped changes nothing a player can see.
        Scenario::new("Batterskull under Doubling Season attaches to one of two Germs")
            .interaction(&[Card::DoublingSeason])
            .hand(P0, &[SKULL])
            .battlefield(
                P0,
                &[
                    Card::DoublingSeason,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.casts(SKULL),
                Resolve,
                Resolve,
                ME.controls(SKULL, 1),
                ME.controls(GERM, 1),
                ME.token_pt(GERM, 4, 4),
            ]),
        Scenario::new("Batterskull returns to its owner's hand and its Germ dies")
            .hand(P0, &[SKULL])
            .battlefield(P0, &[Card::Island; 8])
            .actions(&[
                ME.casts(SKULL),
                Resolve,
                Resolve,
                ME.activates(SKULL, 2),
                Resolve,
                ME.has(Zone::Hand, SKULL, 1),
                ME.controls(SKULL, 0),
                ME.controls(GERM, 0),
            ]),
        Scenario::new("Batterskull equips another creature")
            .battlefield(
                P0,
                &[
                    SKULL,
                    Prop::Vanilla,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .actions(&[ME.activates(SKULL, 3), Resolve, ME.pt(Prop::Vanilla, 6, 5)]),
    ];
}
