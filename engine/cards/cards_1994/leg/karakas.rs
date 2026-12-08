// Generated from the card store by `just card header`: notes go below the end marker.
//! Karakas
//! Legendary Land
//!
//! {T}: Add {W}.
//! {T}: Return target legendary creature to its owner's hand.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Karakas
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::White)),
        Ability::activated(Cost::TAP)
            .target(&TargetSpec::permanent(Filter::All(&[
                Filter::Supertypes(Supertypes::LEGENDARY),
                creature(),
            ])))
            .effect(&return_to_hand(target())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const KARAKAS: &str = Card::Karakas;
    const RAGAVAN: &str = Card::RagavanNimblePilferer;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Karakas returns Hogaak to its owner's hand")
            .interaction(&[Card::HogaakArisenNecropolis])
            .battlefield(P0, &[KARAKAS])
            .battlefield(P1, &[Card::HogaakArisenNecropolis])
            .actions(&[
                ME.activates(KARAKAS, 1),
                Resolve,
                THEM.has(Zone::Hand, Card::HogaakArisenNecropolis, 1),
            ]),
        Scenario::new("Karakas can return only the legendary creature")
            .interaction(&[RAGAVAN, Card::ThaliaGuardianOfThraben])
            .battlefield(P0, &[KARAKAS, Card::ThaliaGuardianOfThraben])
            .battlefield(P1, &[RAGAVAN, Prop::Vanilla])
            .actions(&[
                ME.activates(KARAKAS, 1),
                ME.deciding(DecisionKind::Target, 2),
                ME.targets(RAGAVAN),
                Resolve,
                THEM.has(Zone::Hand, RAGAVAN, 1),
                THEM.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("Karakas can return its controller's legendary creature")
            .interaction(&[RAGAVAN])
            .battlefield(P0, &[KARAKAS, RAGAVAN])
            .actions(&[
                ME.activates(KARAKAS, 1),
                Resolve,
                ME.has(Zone::Hand, RAGAVAN, 1),
            ]),
        Scenario::new("Blood Moon replaces Karakas's abilities with red mana")
            .interaction(&[Card::BloodMoon, Card::LightningBolt, RAGAVAN])
            .battlefield(P0, &[KARAKAS])
            .battlefield(P1, &[Card::BloodMoon, RAGAVAN])
            .hand(P0, &[Card::LightningBolt])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 2),
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
                THEM.controls(RAGAVAN, 1),
            ]),
        Scenario::new("Pithing Needle stops Karakas's return ability but leaves its mana ability")
            .interaction(&[Card::PithingNeedle, RAGAVAN])
            .battlefield(P0, &[Card::Forest, KARAKAS])
            .battlefield(P1, &[RAGAVAN])
            .hand(P0, &[Card::PithingNeedle, Prop::Artifact])
            .actions(&[
                ME.casts(Card::PithingNeedle),
                Resolve,
                ME.names(KARAKAS),
                ME.deciding(DecisionKind::Priority, 2),
                ME.casts(Prop::Artifact),
                ME.tapped(KARAKAS, 1),
            ]),
    ];
}
