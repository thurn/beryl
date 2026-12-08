// Generated from the card store by `just card header`: notes go below the end marker.
//! Boseiju, Who Endures
//! Legendary Land
//!
//! {T}: Add {G}.
//! Channel — {1}{G}, Discard this card: Destroy target artifact, enchantment, or nonbasic land an
//! opponent controls. That player may search their library for a land card with a basic land type,
//! put it onto the battlefield, then shuffle. This ability costs {1} less to activate for each
//! legendary creature you control.
// End of the generated card header.

use crate::prelude::*;

const CONTROLLER: Players = Players::ControllerOf(target());
const BASIC_LAND_TYPE: Filter = Filter::AnyOf(&[
    Filter::Subtype(Subtype::Plains),
    Filter::Subtype(Subtype::Island),
    Filter::Subtype(Subtype::Swamp),
    Filter::Subtype(Subtype::Mountain),
    Filter::Subtype(Subtype::Forest),
]);

pub static CARD: CardDef = Printed::BoseijuWhoEndures
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Green)),
        Ability::channel(mana("{1}{G}"))
            .target(&TargetSpec::permanent(Filter::All(&[
                Filter::AnyOf(&[
                    Filter::Types(Types::ARTIFACT),
                    Filter::Types(Types::ENCHANTMENT),
                    nonbasic_land(),
                ]),
                Filter::Whose(&Players::EachOpponent),
            ])))
            .effect(&sequence(&[
                destroy(target()),
                may(
                    CONTROLLER,
                    &search(
                        CONTROLLER,
                        Filter::All(&[land(), BASIC_LAND_TYPE]),
                        Found::OntoBattlefield,
                    ),
                ),
            ]))
            .costs_less_by(&Amount::Count(&Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::All(&[
                    creature(),
                    Filter::Supertypes(Supertypes::LEGENDARY),
                    Filter::Whose(&Players::You),
                ]),
            })),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BOSEIJU: &str = Card::BoseijuWhoEndures;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Boseiju can be played as a land and tapped for green")
            .hand(P0, &[BOSEIJU, Prop::GreenCreature])
            .battlefield(P0, &[Card::Plains])
            .actions(&[
                ME.plays(BOSEIJU),
                ME.casts(Prop::GreenCreature),
                Resolve,
                ME.controls(Prop::GreenCreature, 1),
                ME.tapped(BOSEIJU, 1),
            ]),
        Scenario::new("Channel discards Boseiju before the opponent searches for a dual land")
            .hand(P0, &[BOSEIJU])
            .battlefield(P0, &[Card::Forest, Card::Plains])
            .battlefield(P1, &[Prop::Artifact])
            .library(P1, &[Prop::NonbasicLand, Card::Forest])
            .actions(&[
                ME.activates(BOSEIJU, 1),
                stack(1),
                ME.has(Zone::Hand, BOSEIJU, 0),
                ME.has(Zone::Graveyard, BOSEIJU, 1),
                ME.tapped(Card::Forest, 1),
                ME.tapped(Card::Plains, 1),
                Resolve,
                THEM.yes(),
                THEM.picks_up_to(Prop::NonbasicLand),
                THEM.controls(Prop::NonbasicLand, 1),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
            ]),
        Scenario::new("The controller of the destroyed nonbasic land can decline the search")
            .hand(P0, &[BOSEIJU])
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .battlefield(P1, &[Prop::NonbasicLand])
            .library(P1, &[Card::Plains, Card::Forest])
            .actions(&[
                ME.activates(BOSEIJU, 1),
                Resolve,
                THEM.no(),
                THEM.has(Zone::Graveyard, Prop::NonbasicLand, 1),
                THEM.controls(Card::Plains, 0),
                THEM.controls(Card::Forest, 0),
            ]),
        Scenario::new("A legendary creature reduces Channel to one green mana")
            .interaction(&[Card::AdelineResplendentCathar, Card::SylvanLibrary])
            .hand(P0, &[BOSEIJU])
            .battlefield(P0, &[Card::Forest, Card::AdelineResplendentCathar])
            .battlefield(P1, &[Card::SylvanLibrary])
            .library(P1, &[Card::Plains, Card::Forest])
            .actions(&[
                ME.activates(BOSEIJU, 1),
                ME.tapped(Card::Forest, 1),
                Resolve,
                THEM.yes(),
                THEM.picks_up_to(Card::Forest),
                THEM.controls(Card::Forest, 1),
                THEM.has(Zone::Graveyard, Card::SylvanLibrary, 1),
            ]),
        Scenario::new("The opponent who controls a regenerated target may still search")
            .at(2, P1, TurnStep::PrecombatMain)
            .interaction(&[Card::ControlMagic])
            .hand(P0, &[BOSEIJU])
            .battlefield(P0, &[Card::Forest, Card::Forest, Card::Ornithopter])
            .hand(P1, &[Card::ControlMagic, Prop::Regeneration])
            .battlefield(
                P1,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Plains,
                ],
            )
            .library(P1, &[Card::Forest, Card::Forest])
            .actions(&[
                THEM.casts(Card::ControlMagic),
                Resolve,
                THEM.controls(Card::Ornithopter, 1),
                THEM.passes(),
                ME.activates(BOSEIJU, 1),
                ME.targets(Card::Ornithopter),
                THEM.casts(Prop::Regeneration),
                Resolve,
                Resolve,
                THEM.yes(),
                THEM.picks_up_to(Card::Forest),
                THEM.controls(Card::Forest, 1),
                THEM.controls(Card::Ornithopter, 1),
            ]),
        Scenario::new("Boseiju cannot channel without a legal target")
            .hand(P0, &[BOSEIJU, Prop::Artifact])
            .battlefield(P0, &[Card::Forest, Card::Forest, Prop::Artifact])
            .battlefield(P1, &[Card::Forest, Prop::GreenCreature])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 2),
                ME.has(Zone::Hand, BOSEIJU, 1),
            ]),
    ];
}
