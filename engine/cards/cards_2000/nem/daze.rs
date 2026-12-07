// Generated from the card store by `just card header`: notes go below the end marker.
//! Daze {1}{U}
//! Instant
//!
//! You may return an Island you control to its owner's hand rather than pay this spell's mana cost.
//! Counter target spell unless its controller pays {1}.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Daze
    .abilities(&[Ability::spell().target(&TargetSpec::spell()).effect(
        &unless_its_controller_pays(&counter(target()), ManaCost::generic(1)),
    )])
    .casting(&[CastingOption::Alternative {
        condition: None,
        cost: ManaCost::NONE,
        parts: &[CostPart::return_to_hand(Filter::Subtype(Subtype::Island))],
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Daze alternative cost under Thalia costs one mana")
            .interaction(&[Card::ThaliaGuardianOfThraben])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Plains, Card::ThaliaGuardianOfThraben])
            .permanents(P0, &[Permanent::new(Card::Island).tapped()])
            .hand(P0, &[Card::Daze])
            .battlefield(
                P1,
                &[
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .hand(P1, &[Prop::Artifact, Card::Counterspell])
            .actions(&[
                THEM.casts(Prop::Artifact),
                THEM.passes(),
                Action::Cast {
                    player: P0,
                    card: Card::Daze,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                THEM.passes(),
                ME.tapped(Card::Plains, 1),
                ME.has(Zone::Hand, Card::Island, 1),
                THEM.no(),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
            ]),
        Scenario::new("Daze alternative cost under Trinisphere costs three mana")
            .interaction(&[Card::Trinisphere])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(
                P0,
                &[Card::Plains, Card::Plains, Card::Plains, Card::Trinisphere],
            )
            .permanents(P0, &[Permanent::new(Card::Island).tapped()])
            .hand(P0, &[Card::Daze])
            .battlefield(
                P1,
                &[
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .hand(P1, &[Prop::Artifact, Card::Counterspell])
            .actions(&[
                THEM.casts(Prop::Artifact),
                THEM.passes(),
                Action::Cast {
                    player: P0,
                    card: Card::Daze,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                THEM.passes(),
                ME.tapped(Card::Plains, 3),
                ME.has(Zone::Hand, Card::Island, 1),
                THEM.no(),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
            ]),
        Scenario::new("Daze for mana when the spell's controller pays")
            .battlefield(P0, &[Card::Plains, Card::Plains])
            .hand(P0, &[Prop::Artifact])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P1, &[Card::Daze])
            .actions(&[
                ME.casts(Prop::Artifact),
                THEM.casts(Card::Daze),
                ME.yes(),
                ME.controls(Prop::Artifact, 1),
                ME.tapped(Card::Plains, 2),
            ]),
        Scenario::new("Daze returning an Island when the spell's controller declines")
            .battlefield(P0, &[Card::Plains, Card::Plains])
            .hand(P0, &[Prop::Artifact])
            .battlefield(P1, &[Card::Island])
            .hand(P1, &[Card::Daze])
            .actions(&[
                ME.casts(Prop::Artifact),
                Action::Cast {
                    player: P1,
                    card: Card::Daze,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.no(),
                THEM.has(Zone::Battlefield, Card::Island, 0),
                ME.has(Zone::Graveyard, Prop::Artifact, 1),
            ]),
        Scenario::new("Daze returning an Island when cast for its alternative cost")
            .at(2, P1, TurnStep::PrecombatMain)
            .library(P0, &[Prop::Vanilla; 10])
            .battlefield(P0, &[Card::Island, Card::Tundra])
            .hand(P0, &[Card::Daze])
            .battlefield(P1, &[Card::Plains, Card::Plains])
            .hand(P1, &[Prop::Artifact])
            .actions(&[
                THEM.casts(Prop::Artifact),
                Action::Cast {
                    player: P0,
                    card: Card::Daze,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.picks(Card::Island),
                THEM.no(),
                ME.has(Zone::Hand, Card::Island, 1),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
            ]),
    ];
}
