// Generated from the card store by `just card header`: notes go below the end marker.
//! Mox Opal {0}
//! Legendary Artifact
//!
//! Metalcraft — {T}: Add one mana of any color. Activate only if you control three or more
//! artifacts.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MoxOpal
    .abilities(&[
        Ability::mana(Cost::TAP, ManaSet::any_color(1)).only_if(&Condition::Compare(
            Amount::Count(&Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::All(&[
                    Filter::Types(Types::ARTIFACT),
                    Filter::Whose(&Players::You),
                ]),
            }),
            Comparison::AtLeast,
            Amount::Fixed(3),
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MOX: &str = Card::MoxOpal;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Mox Opal adds mana with three artifacts")
            .battlefield(P0, &[MOX, Prop::Artifact, Prop::Artifact])
            .actions(&[
                ME.activates(MOX, 0),
                ME.chooses_color(Colors::RED),
                ME.mana(ManaColor::Red, 1),
            ]),
        Scenario::new("Mox Opal cannot be activated with only two artifacts")
            .battlefield(P0, &[MOX, Prop::Artifact])
            .actions(&[THEM.deciding(DecisionKind::Priority, 2)]),
        // The second Opal is the third artifact and so could tap for mana, but the legend rule
        // is checked before anyone has priority: one Opal is put into the graveyard first,
        // leaving two artifacts and no metalcraft.
        Scenario::new("two Mox Opals meet the legend rule before either can tap")
            .battlefield(P0, &[MOX, Prop::Artifact])
            .hand(P0, &[MOX])
            .actions(&[
                ME.casts(MOX),
                Resolve,
                ME.picks(MOX),
                ME.controls(MOX, 1),
                ME.has(Zone::Graveyard, MOX, 1),
                ME.tapped(MOX, 0),
            ]),
    ];
}
