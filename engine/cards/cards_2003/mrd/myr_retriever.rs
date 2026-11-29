// Generated from the card store by `just card header`: notes go below the end marker.
//! Myr Retriever {2}
//! Artifact Creature — Myr, 1/1
//!
//! When this creature dies, return another target artifact card from your graveyard to your hand.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MyrRetriever
    .abilities(&[Ability::triggered(&Trigger::DIES)
        .target(
            &TargetSpec::graveyard_card(Filter::All(&[Filter::Types(Types::ARTIFACT), yours()]))
                .other(),
        )
        .effect(&return_to_hand(target()))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 603.3 lets the surviving graveyard card be chosen once the sacrifice is paid.
        Scenario::new("Two Retrievers return one another for three rounds")
            .interaction(&[Card::KrarkClanIronworks])
            .battlefield(P0, &[Card::KrarkClanIronworks, Card::MyrRetriever])
            .graveyard(P0, &[Card::MyrRetriever])
            .actions(&[
                ME.activates(Card::KrarkClanIronworks, 0),
                ME.picks(Card::MyrRetriever),
                Resolve,
                ME.has(Zone::Hand, Card::MyrRetriever, 1),
                ME.casts(Card::MyrRetriever),
                ME.answers(DecisionKind::PaymentPlan, Pick::Plan { i: 0 }),
                Resolve,
                ME.controls(Card::MyrRetriever, 1),
                ME.has(Zone::Graveyard, Card::MyrRetriever, 1),
                ME.activates(Card::KrarkClanIronworks, 0),
                ME.picks(Card::MyrRetriever),
                Resolve,
                ME.has(Zone::Hand, Card::MyrRetriever, 1),
                ME.casts(Card::MyrRetriever),
                ME.answers(DecisionKind::PaymentPlan, Pick::Plan { i: 0 }),
                Resolve,
                ME.controls(Card::MyrRetriever, 1),
                ME.has(Zone::Graveyard, Card::MyrRetriever, 1),
                ME.activates(Card::KrarkClanIronworks, 0),
                ME.picks(Card::MyrRetriever),
                Resolve,
                ME.has(Zone::Hand, Card::MyrRetriever, 1),
                ME.casts(Card::MyrRetriever),
                ME.answers(DecisionKind::PaymentPlan, Pick::Plan { i: 0 }),
                Resolve,
                ME.controls(Card::MyrRetriever, 1),
                ME.has(Zone::Graveyard, Card::MyrRetriever, 1),
            ]),
        // CR 603.3 puts the death trigger on the stack after casting is complete.
        Scenario::new("A Retriever sacrificed during payment returns the other sacrifice")
            .interaction(&[Card::KrarkClanIronworks])
            .battlefield(
                P0,
                &[
                    Card::KrarkClanIronworks,
                    Card::MyrRetriever,
                    Prop::ColorlessCreature,
                ],
            )
            .hand(P0, &[Card::KrarkClanIronworks])
            .actions(&[
                ME.casts(Card::KrarkClanIronworks),
                ME.picks(Prop::ColorlessCreature),
                ME.picks(Card::MyrRetriever),
                ME.answers(DecisionKind::PaymentPlan, Pick::Plan { i: 0 }),
                stack(2),
                Resolve,
                ME.has(Zone::Hand, Prop::ColorlessCreature, 1),
                Resolve,
                ME.controls(Card::KrarkClanIronworks, 2),
            ]),
        // CR 603.6c: a leaves-the-battlefield ability looks back to the event, so
        // another artifact that died at the same time is in the graveyard when targets are chosen.
        Scenario::new("A Retriever returns an artifact creature that died with it")
            .interaction(&[Card::Damn, Card::GoldMyr])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::MyrRetriever,
                    Card::GoldMyr,
                ],
            )
            .hand(P0, &[Card::Damn])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::Damn,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                Resolve,
                ME.has(Zone::Hand, Card::GoldMyr, 1),
                ME.has(Zone::Graveyard, Card::MyrRetriever, 1),
            ]),
        Scenario::new("A dying Retriever returns another artifact")
            .interaction(&[Card::Damn])
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::MyrRetriever])
            .hand(P0, &[Card::Damn])
            .graveyard(P0, &[Prop::Equipment])
            .actions(&[
                ME.casts(Card::Damn),
                Resolve,
                Resolve,
                ME.has(Zone::Hand, Prop::Equipment, 1),
                ME.has(Zone::Graveyard, Card::MyrRetriever, 1),
            ]),
        Scenario::new("Exiling the Retriever does not return an artifact")
            .battlefield(P0, &[Card::Plains])
            .hand(P0, &[Prop::Artifact])
            .battlefield(P1, &[Card::MyrRetriever])
            .graveyard(P1, &[Prop::Equipment])
            .actions(&[
                ME.casts(Prop::Artifact),
                Resolve,
                Resolve,
                THEM.has(Zone::Exile, Card::MyrRetriever, 1),
                THEM.has(Zone::Graveyard, Prop::Equipment, 1),
                THEM.has(Zone::Hand, Prop::Equipment, 0),
            ]),
    ];
}
