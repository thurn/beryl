// Generated from the card store by `just card header`: notes go below the end marker.
//! Temur Sabertooth {2}{G}{G}
//! Creature — Cat, 4/3
//!
//! {1}{G}: You may return another creature you control to its owner's hand. If you do, this
//! creature gains indestructible until end of turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::TemurSabertooth
    .abilities(&[
        Ability::activated(Cost::mana(mana("{1}{G}"))).effect(&sequence(&[
            may_choose(
                you(),
                Objects::Other(&permanents_controlled_by(&you(), creature())),
                Prompt::new(Purpose::Look)
                    .most(1)
                    .places(Place::Hand, Place::None),
            ),
            return_to_hand(those()),
            if_then(
                Condition::Did,
                &modify(
                    this(),
                    &[Modification::AddKeywords(Keywords::INDESTRUCTIBLE)],
                    Duration::EndOfTurn,
                ),
            ),
        ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SABERTOOTH: &str = Card::TemurSabertooth;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Temur Sabertooth can return a creature with shroud as it resolves")
            .interaction(&[Card::ElvishLookout, Card::LightningBolt])
            .at(1, P0, TurnStep::PostcombatMain)
            .battlefield(
                P0,
                &[
                    SABERTOOTH,
                    Card::ElvishLookout,
                    Prop::GreenCreature,
                    Card::Forest,
                    Card::Forest,
                ],
            )
            .battlefield(P1, &[Card::Mountain, Prop::Vanilla])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                ME.activates(SABERTOOTH, 0),
                stack(1),
                Resolve,
                ME.yes(),
                ME.deciding(DecisionKind::ChooseObject, 2),
                ME.picks(Card::ElvishLookout),
                ME.has(Zone::Hand, Card::ElvishLookout, 1),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.casts(Card::LightningBolt),
                THEM.targets(SABERTOOTH),
                Resolve,
                ME.has(Zone::Graveyard, SABERTOOTH, 1),
            ]),
        Scenario::new("Temur Sabertooth gains indestructible before lethal damage")
            .interaction(&[Card::LightningBolt])
            .battlefield(
                P0,
                &[
                    SABERTOOTH,
                    Prop::GreenCreature,
                    Prop::Vanilla,
                    Card::Forest,
                    Card::Forest,
                ],
            )
            .battlefield(P1, &[Card::Mountain])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                ME.passes(),
                THEM.casts(Card::LightningBolt),
                THEM.targets(SABERTOOTH),
                ME.activates(SABERTOOTH, 0),
                Resolve,
                ME.yes(),
                ME.picks(Prop::GreenCreature),
                Resolve,
                ME.controls(SABERTOOTH, 1),
                ME.has(Zone::Hand, Prop::GreenCreature, 1),
            ]),
        Scenario::new("Temur Sabertooth can decline the return while resolving")
            .interaction(&[Card::LightningBolt])
            .battlefield(
                P0,
                &[SABERTOOTH, Prop::GreenCreature, Card::Forest, Card::Forest],
            )
            .battlefield(P1, &[Card::Mountain])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                ME.passes(),
                THEM.casts(Card::LightningBolt),
                THEM.targets(SABERTOOTH),
                ME.activates(SABERTOOTH, 0),
                Resolve,
                ME.no(),
                Resolve,
                ME.has(Zone::Graveyard, SABERTOOTH, 1),
                ME.controls(Prop::GreenCreature, 1),
            ]),
    ];
}
