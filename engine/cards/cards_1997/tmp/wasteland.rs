// Generated from the card store by `just card header`: notes go below the end marker.
//! Wasteland
//! Land
//!
//! {T}: Add {C}.
//! {T}, Sacrifice this land: Destroy target nonbasic land.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Wasteland
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless)),
        Ability::activated(tap_and_sacrifice())
            .target(&TargetSpec::permanent(nonbasic_land()))
            .effect(&destroy(target())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Wasteland sacrifices itself to destroy a nonbasic land")
            .battlefield(P0, &[Card::Wasteland])
            .battlefield(P1, &[Prop::NonbasicLand])
            .actions(&[
                ME.activates(Card::Wasteland, 1),
                ME.targets(Prop::NonbasicLand),
                Resolve,
                ME.has(Zone::Graveyard, Card::Wasteland, 1),
                THEM.has(Zone::Graveyard, Prop::NonbasicLand, 1),
            ]),
        Scenario::new("a tapped Wasteland cannot be activated")
            .battlefield(P0, &[Card::Wasteland])
            .battlefield(P1, &[Prop::NonbasicLand])
            .actions(&[
                ME.activates(Card::Wasteland, 0),
                ME.tapped(Card::Wasteland, 1),
                ME.deciding(DecisionKind::Priority, 1),
            ]),
        // Dark Depths is gone when the Stage's ability would resolve, so the ability has no
        // target and the Stage stays as it was. Vellum gives nobody priority with only that
        // ability left on the stack (both players could only pass), so it is gone as soon as
        // Wasteland's ability resolves, where Forge has its players pass first.
        Scenario::new("Wasteland on Dark Depths in response to Thespian's Stage's copy ability")
            .interaction(&[Card::ThespiansStage, Card::DarkDepths])
            .battlefield(P0, &[Card::ThespiansStage, Card::Island, Card::Island])
            .battlefield(P1, &[Card::Wasteland])
            .permanents(
                P1,
                &[Permanent::new(Card::DarkDepths).counters(CounterKind::Ice, 10)],
            )
            .actions(&[
                ME.activates(Card::ThespiansStage, 1),
                ME.targets(Card::DarkDepths),
                THEM.activates(Card::Wasteland, 1),
                THEM.targets(Card::DarkDepths),
                Resolve,
                THEM.has(Zone::Graveyard, Card::DarkDepths, 1),
                ME.controls(Card::ThespiansStage, 1),
                ME.controls("Marit Lage", 0),
            ]),
    ];
}
