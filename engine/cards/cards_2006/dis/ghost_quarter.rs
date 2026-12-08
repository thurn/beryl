// Generated from the card store by `just card header`: notes go below the end marker.
//! Ghost Quarter
//! Land
//!
//! {T}: Add {C}.
//! {T}, Sacrifice this land: Destroy target land. Its controller may search their library for a
//! basic land card, put it onto the battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

const BASIC_LAND: Filter = Filter::All(&[Filter::Supertypes(Supertypes::BASIC), land()]);

pub static CARD: CardDef = Printed::GhostQuarter
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless)),
        Ability::activated(tap_and_sacrifice())
            .target(&TargetSpec::permanent(land()))
            .effect(&sequence(&[
                destroy(target()),
                may(
                    its_controller(),
                    &search(its_controller(), BASIC_LAND, Found::OntoBattlefield),
                ),
            ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const QUARTER: &str = Card::GhostQuarter;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("The destroyed land's controller can find an untapped basic land")
            .battlefield(P0, &[QUARTER])
            .hand(P0, &[Card::Plains])
            .battlefield(P1, &[Prop::NonbasicLand])
            .library(P1, &[Card::Island, Prop::NonbasicLand])
            .actions(&[
                ME.activates(QUARTER, 1),
                ME.targets(Prop::NonbasicLand),
                ME.has(Zone::Graveyard, QUARTER, 1),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::NonbasicLand, 1),
                THEM.yes(),
                THEM.picks_up_to(Card::Island),
                THEM.controls(Card::Island, 1),
                THEM.tapped(Card::Island, 0),
                THEM.has(Zone::Library, Prop::NonbasicLand, 1),
            ]),
        Scenario::new("The controller searches when the destroyed land has a different owner")
            .interaction(&[Card::ControlMagic, Card::DryadArbor])
            .battlefield(
                P0,
                &[
                    QUARTER,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .hand(P0, &[Card::ControlMagic, Card::Plains])
            .battlefield(P1, &[Card::DryadArbor])
            .library(P0, &[Card::Forest])
            .library(P1, &[Card::Mountain])
            .actions(&[
                ME.casts(Card::ControlMagic),
                Resolve,
                ME.controls(Card::DryadArbor, 1),
                ME.activates(QUARTER, 1),
                ME.targets(Card::DryadArbor),
                Resolve,
                ME.yes(),
                ME.picks_up_to(Card::Forest),
                ME.controls(Card::Forest, 1),
                THEM.has(Zone::Graveyard, Card::DryadArbor, 1),
                THEM.has(Zone::Library, Card::Mountain, 1),
            ]),
        Scenario::new("A tapped Ghost Quarter cannot destroy a land")
            .permanents(P0, &[Permanent::new(QUARTER).tapped()])
            .battlefield(P1, &[Card::Island])
            .hand(P0, &[Card::Plains])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
        Scenario::new("The destroyed land's controller can decline to search")
            .battlefield(P0, &[QUARTER])
            .hand(P0, &[Card::Plains])
            .battlefield(P1, &[Card::Plains])
            .library(P1, &[Card::Island, Card::Plains])
            .actions(&[
                ME.activates(QUARTER, 1),
                ME.targets(Card::Plains),
                Resolve,
                THEM.no(),
                THEM.has(Zone::Graveyard, Card::Plains, 1),
                THEM.library_top(&[Card::Island, Card::Plains]),
            ]),
        Scenario::new("The controller of an indestructible land can still search")
            .interaction(&[Card::DarksteelCitadel])
            .battlefield(P0, &[QUARTER])
            .hand(P0, &[Card::Plains])
            .battlefield(P1, &[Card::DarksteelCitadel])
            .library(P1, &[Card::Island])
            .actions(&[
                ME.activates(QUARTER, 1),
                ME.targets(Card::DarksteelCitadel),
                Resolve,
                THEM.controls(Card::DarksteelCitadel, 1),
                THEM.yes(),
                THEM.picks_up_to(Card::Island),
                THEM.controls(Card::Island, 1),
            ]),
        Scenario::new("Ghost Quarter can target itself but then does not resolve")
            .battlefield(P0, &[QUARTER])
            .hand(P0, &[Card::Plains])
            .library(P0, &[Card::Island])
            .actions(&[
                ME.activates(QUARTER, 1),
                ME.has(Zone::Graveyard, QUARTER, 1),
                Resolve,
                stack(0),
                ME.controls(Card::Island, 0),
                ME.library_top(&[Card::Island]),
            ]),
        Scenario::new("Removing the target land in response prevents the search")
            .interaction(&[Card::StripMine])
            .battlefield(P0, &[QUARTER])
            .hand(P0, &[Card::Plains])
            .battlefield(P1, &[Card::StripMine])
            .library(P1, &[Card::Island])
            .actions(&[
                ME.activates(QUARTER, 1),
                ME.targets(Card::StripMine),
                THEM.activates(Card::StripMine, 1),
                Resolve,
                advance_to(1, TurnStep::PostcombatMain),
                stack(0),
                THEM.has(Zone::Graveyard, Card::StripMine, 1),
                THEM.library_top(&[Card::Island]),
            ]),
    ];
}
