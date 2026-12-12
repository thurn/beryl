// Generated from the card store by `just card header`: notes go below the end marker.
//! Rabbit Battery {R}
//! Artifact Creature — Equipment Rabbit, 1/1
//!
//! Haste
//! Equipped creature gets +1/+1 and has haste.
//! Reconfigure {R} ({R}: Attach to target creature you control; or unattach from a creature.
//! Reconfigure only as a sorcery. While attached, this isn't a creature.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::RabbitBattery
    .keywords(Keywords::HASTE)
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: Objects::AttachedTo,
            condition: None,
            modifications: &[
                Modification::ModifyPt(1, 1),
                Modification::AddKeywords(Keywords::HASTE),
            ],
        }),
        Ability::reconfigure_attach(mana("{R}")),
        Ability::reconfigure_unattach(mana("{R}")),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BATTERY: &str = Card::RabbitBattery;

    pub const SCENARIOS: &[Scenario] = &[
        // The creature entered this turn and has no haste of its own: the Battery gives it haste
        // once it is attached, so it can attack.
        Scenario::new("Rabbit Battery gives haste to a creature that just entered")
            .hand(P0, &[Prop::Vanilla])
            .battlefield(
                P0,
                &[
                    BATTERY,
                    Card::Island,
                    Card::Island,
                    Card::Mountain,
                    Card::Mountain,
                ],
            )
            .library(P0, &[Card::Mountain])
            .library(P1, &[Card::Mountain])
            .actions(&[
                ME.casts(Prop::Vanilla),
                Resolve,
                ME.activates(BATTERY, 1),
                Resolve,
                ME.creature(BATTERY, false),
                ME.pt(Prop::Vanilla, 3, 2),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                ME.tapped(Prop::Vanilla, 1),
            ]),
    ];
}
