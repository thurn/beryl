// Generated from the card store by `just card header`: notes go below the end marker.
//! Sowing Mycospawn {3}{G}
//! Creature — Eldrazi Fungus, 3/3
//!
//! Devoid (This card has no color.)
//! Kicker {1}{C} (You may pay an additional {1}{C} as you cast this spell.)
//! When you cast this spell, search your library for a land card, put it onto the battlefield, then
//! shuffle.
//! When you cast this spell, if it was kicked, exile target land.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SowingMycospawn
    .keywords(Keywords::DEVOID)
    .abilities(&[
        Ability::triggered(&Trigger::CAST)
            .on_the_stack()
            .effect(&search(you(), land(), Found::OntoBattlefield)),
        Ability::triggered(&Trigger::CAST)
            .on_the_stack()
            .only_if(&Condition::Paid(CastingKind::Kicker))
            .target(&TargetSpec::permanent(land()))
            .effect(&exile(target())),
    ])
    .casting(&[CastingOption::Kicker {
        cost: mana("{1}{C}"),
        min_x: 0,
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MYCOSPAWN: &str = Card::SowingMycospawn;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Sowing Mycospawn stays colorless after losing devoid")
            .interaction(&[Card::Humility])
            .battlefield(P0, &[MYCOSPAWN, Card::Humility])
            .hand(P0, &[Card::Island])
            .actions(&[ME.colored(Zone::Battlefield, MYCOSPAWN, Colors::NONE)]),
        Scenario::new("Painter's Servant gives Sowing Mycospawn a color in three zones")
            .interaction(&[Card::PaintersServant])
            .battlefield(P0, &[MYCOSPAWN, Card::Plains, Card::Plains])
            .hand(P0, &[MYCOSPAWN, Card::PaintersServant])
            .graveyard(P0, &[MYCOSPAWN])
            .actions(&[
                ME.colored(Zone::Hand, MYCOSPAWN, Colors::NONE),
                ME.colored(Zone::Graveyard, MYCOSPAWN, Colors::NONE),
                ME.casts(Card::PaintersServant),
                Resolve,
                ME.chooses_color(Colors::BLUE),
                ME.colored(Zone::Battlefield, MYCOSPAWN, Colors::BLUE),
                ME.colored(Zone::Hand, MYCOSPAWN, Colors::BLUE),
                ME.colored(Zone::Graveyard, MYCOSPAWN, Colors::BLUE),
            ]),
        Scenario::new("Kicked Sowing Mycospawn's cast triggers survive Counterspell")
            .interaction(&[Card::StripMine])
            .hand(P0, &[MYCOSPAWN])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::StripMine,
                    Card::StripMine,
                ],
            )
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island])
            .hand(P1, &[Card::Counterspell])
            .library(P0, &[Card::Plains, Card::Mountain])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: MYCOSPAWN,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Action::order_trigger(P0, MYCOSPAWN, 1),
                ME.targets(Card::Island),
                THEM.casts(Card::Counterspell),
                ME.picks_up_to(Card::Plains),
                Resolve,
                ME.controls(Card::Plains, 1),
                THEM.has(Zone::Exile, Card::Island, 1),
                ME.has(Zone::Graveyard, MYCOSPAWN, 1),
            ]),
        Scenario::new("Sowing Mycospawn searches when cast without kicker")
            .hand(P0, &[MYCOSPAWN])
            .battlefield(P0, &[Card::Forest; 4])
            .library(P0, &[Card::Island, Card::Plains])
            .actions(&[
                ME.casts(MYCOSPAWN),
                stack(2),
                Resolve,
                ME.picks_up_to(Card::Island),
                ME.controls(Card::Island, 1),
                Resolve,
                ME.controls(MYCOSPAWN, 1),
            ]),
        Scenario::new("Kicked Sowing Mycospawn exiles a land and searches")
            .interaction(&[Card::StripMine])
            .hand(P0, &[MYCOSPAWN])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::StripMine,
                    Card::StripMine,
                ],
            )
            .battlefield(P1, &[Card::Island])
            .library(P0, &[Card::Plains, Card::Mountain])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: MYCOSPAWN,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Action::order_trigger(P0, MYCOSPAWN, 1),
                ME.targets(Card::Island),
                Resolve,
                ME.picks_up_to(Card::Plains),
                ME.controls(Card::Plains, 1),
                Resolve,
                THEM.has(Zone::Exile, Card::Island, 1),
                Resolve,
                ME.controls(MYCOSPAWN, 1),
            ]),
    ];
}
