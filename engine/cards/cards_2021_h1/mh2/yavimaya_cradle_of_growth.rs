// Generated from the card store by `just card header`: notes go below the end marker.
//! Yavimaya, Cradle of Growth
//! Legendary Land
//!
//! Each land is a Forest in addition to its other land types.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::YavimayaCradleOfGrowth
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: permanents(land()),
        condition: None,
        modifications: &[Modification::AddSubtype(Subtype::Forest)],
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const YAVIMAYA: &str = Card::YavimayaCradleOfGrowth;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Yavimaya lets Dark Depths and Maze of Ith pay green mana")
            .interaction(&[Card::DarkDepths, Card::MazeOfIth])
            .permanents(
                P0,
                &[
                    Permanent::new(YAVIMAYA).tapped(),
                    Permanent::new(Card::DarkDepths).counters(CounterKind::Ice, 10),
                    Permanent::new(Card::MazeOfIth),
                ],
            )
            .hand(P0, &[Prop::GreenCreature])
            .actions(&[
                ME.has_subtype(YAVIMAYA, Subtype::Forest, true),
                ME.has_subtype(Card::DarkDepths, Subtype::Forest, true),
                ME.has_subtype(Card::MazeOfIth, Subtype::Forest, true),
                ME.casts(Prop::GreenCreature),
                Resolve,
                ME.controls(Prop::GreenCreature, 1),
                ME.tapped(Card::DarkDepths, 1),
                ME.tapped(Card::MazeOfIth, 1),
                ME.counters(Card::DarkDepths, CounterKind::Ice, 10),
            ]),
        Scenario::new("The opponent's Tabernacle pays green and still grants its upkeep ability")
            .interaction(&[Card::TheTabernacleAtPendrellVale])
            .battlefield(P0, &[YAVIMAYA])
            .battlefield(P1, &[Card::TheTabernacleAtPendrellVale, Card::Plains])
            .hand(P1, &[Prop::GreenWhiteCreature])
            .actions(&[
                advance_to(2, TurnStep::PrecombatMain),
                THEM.has_subtype(Card::Plains, Subtype::Plains, true),
                THEM.has_subtype(Card::Plains, Subtype::Forest, true),
                THEM.has_subtype(Card::TheTabernacleAtPendrellVale, Subtype::Forest, true),
                THEM.casts(Prop::GreenWhiteCreature),
                Resolve,
                THEM.controls(Prop::GreenWhiteCreature, 1),
                THEM.tapped(Card::TheTabernacleAtPendrellVale, 1),
                advance_to(4, TurnStep::Upkeep),
                stack(1),
                Resolve,
                THEM.no(),
                THEM.has(Zone::Graveyard, Prop::GreenWhiteCreature, 1),
            ]),
        Scenario::new("Misty Rainforest cannot find Yavimaya or a Plains in the library")
            .interaction(&[Card::MistyRainforest])
            .battlefield(P0, &[YAVIMAYA, Card::MistyRainforest])
            .library(P0, &[YAVIMAYA, Card::Plains, Card::Forest])
            .actions(&[
                ME.activates(Card::MistyRainforest, 0),
                Resolve,
                ME.deciding(DecisionKind::ChooseUpTo, 2),
                ME.picks_up_to(Card::Forest),
                ME.controls(Card::Forest, 1),
                ME.has(Zone::Library, YAVIMAYA, 1),
                ME.has(Zone::Library, Card::Plains, 1),
            ]),
    ];
}
