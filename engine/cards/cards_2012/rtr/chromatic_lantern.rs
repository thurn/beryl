// Generated from the card store by `just card header`: notes go below the end marker.
//! Chromatic Lantern {3}
//! Artifact
//!
//! Lands you control have "{T}: Add one mana of any color."
//! {T}: Add one mana of any color.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ChromaticLantern
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: permanents(Filter::All(&[
                Filter::Types(Types::LAND),
                Filter::Whose(&Players::You),
            ])),
            condition: None,
            modifications: &[Modification::grant(0)],
        }),
        Ability::tap_for_mana(ManaSet::any_color(1)),
    ])
    .grants(&[Ability::tap_for_mana(ManaSet::any_color(1))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 613.1f adds the mana ability without removing the land's other abilities.
        Scenario::new("A land keeps its own activated ability under Chromatic Lantern")
            .interaction(&[Card::ThespiansStage])
            .battlefield(
                P0,
                &[
                    Card::ChromaticLantern,
                    Card::ThespiansStage,
                    Card::Island,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.has_subtype(Card::ThespiansStage, Subtype::Island, false),
                ME.has_subtype(Card::Island, Subtype::Island, true),
                ME.activates(Card::ThespiansStage, 1),
                ME.targets(Card::Island),
                Resolve,
                ME.controls(Card::Island, 3),
            ]),
        // CR 613.1d applies the type change before CR 613.1f grants abilities.
        Scenario::new("Blood Moon leaves the Lantern's granted mana ability on a Mountain")
            .interaction(&[Card::BloodMoon])
            .battlefield(P0, &[Card::ChromaticLantern, Card::BloodMoon, Card::Tundra])
            .hand(P0, &[Prop::GreenWhiteCreature])
            .actions(&[
                ME.has_subtype(Card::Tundra, Subtype::Mountain, true),
                ME.has_subtype(Card::Tundra, Subtype::Island, false),
                ME.has_subtype(Card::Tundra, Subtype::Plains, false),
                ME.casts(Prop::GreenWhiteCreature),
                Resolve,
                ME.tapped(Card::Tundra, 1),
                ME.tapped(Card::ChromaticLantern, 1),
                ME.controls(Prop::GreenWhiteCreature, 1),
            ]),
        Scenario::new("Chromatic Lantern taps for white mana to cast a white spell")
            .interaction(&[Card::HolyStrength])
            .battlefield(P0, &[Card::ChromaticLantern, Prop::Vanilla])
            .hand(P0, &[Card::HolyStrength])
            .actions(&[
                ME.casts(Card::HolyStrength),
                Resolve,
                ME.controls(Card::HolyStrength, 1),
            ]),
        Scenario::new("a Forest taps for white mana under Chromatic Lantern")
            .battlefield(P0, &[Card::ChromaticLantern, Card::Forest, Card::Forest])
            .hand(P0, &[Prop::Flier])
            .actions(&[ME.casts(Prop::Flier), Resolve, ME.controls(Prop::Flier, 1)]),
    ];
}
