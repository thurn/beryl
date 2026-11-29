// Generated from the card store by `just card header`: notes go below the end marker.
//! Necrotic Sliver {1}{W}{B}
//! Creature — Sliver, 2/2
//!
//! All Slivers have "{3}, Sacrifice this permanent: Destroy target permanent."
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::NecroticSliver
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: permanents(Filter::Subtype(Subtype::Sliver)),
        condition: None,
        modifications: &[Modification::grant(0)],
    })])
    .grants(&[
        Ability::activated(Cost::of(ManaCost::generic(3), &[CostPart::SACRIFICE]))
            .target(&TargetSpec::permanent(Filter::Any))
            .effect(&destroy(target())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 613.1f: the ability-adding effect gives the ability to each Sliver.
        Scenario::new("Pithing Needle naming Necrotic Sliver allows another Sliver's ability")
            .interaction(&[Card::PithingNeedle, Card::MuscleSliver])
            .battlefield(
                P0,
                &[
                    Card::NecroticSliver,
                    Card::MuscleSliver,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .battlefield(P1, &[Prop::Vanilla])
            .hand(P0, &[Card::PithingNeedle])
            .actions(&[
                ME.casts(Card::PithingNeedle),
                Resolve,
                ME.names(Card::NecroticSliver),
                ME.deciding(DecisionKind::Priority, 2),
                Action::activate_granted(P0, Card::MuscleSliver, 0),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.has(Zone::Graveyard, Card::MuscleSliver, 1),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.controls(Card::NecroticSliver, 1),
            ]),
        // CR 602.2b and CR 601.2h: the cost is paid before the activated ability resolves.
        Scenario::new("Stifle counters a granted ability after its Sliver was sacrificed")
            .interaction(&[Card::Stifle])
            .battlefield(
                P0,
                &[
                    Card::NecroticSliver,
                    Card::Plains,
                    Card::Island,
                    Card::Swamp,
                ],
            )
            .battlefield(P1, &[Prop::Vanilla, Card::Island])
            .hand(P1, &[Card::Stifle])
            .actions(&[
                Action::activate_granted(P0, Card::NecroticSliver, 0),
                ME.targets(Prop::Vanilla),
                ME.has(Zone::Graveyard, Card::NecroticSliver, 1),
                THEM.casts(Card::Stifle),
                THEM.controls(Prop::Vanilla, 1),
                stack(0),
            ]),
        // CR 613.1f: ability-adding effects are applied in layer 6.
        Scenario::new("An opponent's Necrotic Sliver grants a Sliver an ability to destroy it")
            .interaction(&[Card::MuscleSliver])
            .battlefield(
                P0,
                &[Card::MuscleSliver, Card::Plains, Card::Island, Card::Swamp],
            )
            .battlefield(P1, &[Card::NecroticSliver])
            .actions(&[
                Action::activate_granted(P0, Card::MuscleSliver, 0),
                ME.targets(Card::NecroticSliver),
                ME.has(Zone::Graveyard, Card::MuscleSliver, 1),
                Resolve,
                THEM.has(Zone::Graveyard, Card::NecroticSliver, 1),
            ]),
        Scenario::new("non-Sliver permanent does not gain the ability")
            .battlefield(
                P0,
                &[
                    Card::NecroticSliver,
                    Prop::Vanilla,
                    Card::Plains,
                    Card::Island,
                    Card::Swamp,
                ],
            )
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
