// Generated from the card store by `just card header`: notes go below the end marker.
//! Krark-Clan Ironworks {4}
//! Artifact
//!
//! Sacrifice an artifact: Add {C}{C}.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::KrarkClanIronworks
    .abilities(&[Ability::mana(
        Cost::of_parts(&[CostPart::sacrifice(Filter::Types(Types::ARTIFACT))]),
        ManaSet::of(ManaColor::Colorless, 2),
    )])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 605.3b says an activated mana ability resolves immediately without the stack.
        Scenario::new("Pithing Needle and Stifle leave the Ironworks mana ability")
            .interaction(&[Card::PithingNeedle, Card::Stifle])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::KrarkClanIronworks,
                    Prop::ColorlessCreature,
                ],
            )
            .hand(P0, &[Card::PithingNeedle])
            .battlefield(P1, &[Card::Island])
            .hand(P1, &[Card::Stifle])
            .actions(&[
                ME.casts(Card::PithingNeedle),
                ME.answers(DecisionKind::PaymentPlan, Pick::Plan { i: 0 }),
                Resolve,
                ME.names(Card::KrarkClanIronworks),
                ME.activates(Card::KrarkClanIronworks, 0),
                ME.picks(Prop::ColorlessCreature),
                stack(0),
                ME.mana(ManaColor::Colorless, 2),
                THEM.has(Zone::Hand, Card::Stifle, 1),
            ]),
        // CR 608.2b makes the spell fail to resolve when its only target is illegal; CR 500.4
        // empties the unspent mana as the step ends.
        Scenario::new("The Ironworks sacrifices a spell's target in response")
            .interaction(&[Card::GetLost])
            .battlefield(P0, &[Card::KrarkClanIronworks, Prop::ColorlessCreature])
            .battlefield(P1, &[Card::Plains, Card::Plains])
            .hand(P1, &[Card::GetLost])
            .actions(&[
                ME.passes(),
                THEM.casts(Card::GetLost),
                ME.activates(Card::KrarkClanIronworks, 0),
                ME.picks(Prop::ColorlessCreature),
                ME.mana(ManaColor::Colorless, 2),
                Resolve,
                ME.has(Zone::Graveyard, Prop::ColorlessCreature, 1),
                THEM.has(Zone::Graveyard, Card::GetLost, 1),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.mana(ManaColor::Colorless, 0),
            ]),
        // CR 605.3a permits mana abilities while paying a cost, including the Signet's cost.
        Scenario::new("An outlet pays the Signet during a spell payment")
            .interaction(&[Card::AzoriusSignet, Card::MotherOfRunes])
            .battlefield(
                P0,
                &[
                    Card::KrarkClanIronworks,
                    Card::AzoriusSignet,
                    Prop::ColorlessCreature,
                ],
            )
            .hand(P0, &[Card::MotherOfRunes, Prop::Equipment])
            .actions(&[
                ME.casts(Card::MotherOfRunes),
                ME.picks(Prop::ColorlessCreature),
                ME.answers(DecisionKind::PaymentPlan, Pick::Plan { i: 0 }),
                ME.tapped(Card::AzoriusSignet, 1),
                ME.has(Zone::Graveyard, Prop::ColorlessCreature, 1),
                Resolve,
                ME.casts(Prop::Equipment),
                ME.answers(DecisionKind::PaymentPlan, Pick::Plan { i: 0 }),
                Resolve,
                ME.controls(Card::MotherOfRunes, 1),
                ME.controls(Prop::Equipment, 1),
            ]),
    ];
}
