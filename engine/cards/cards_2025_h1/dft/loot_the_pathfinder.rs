// Generated from the card store by `just card header`: notes go below the end marker.
//! Loot, the Pathfinder {2}{G}{U}{R}
//! Legendary Creature — Beast Noble, 2/4
//!
//! Double strike, vigilance, haste
//! Exhaust — {G}, {T}: Add three mana of any one color. (Activate each exhaust ability only once.)
//! Exhaust — {U}, {T}: Draw three cards.
//! Exhaust — {R}, {T}: Loot deals 3 damage to any target.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::LootThePathfinder
    .keywords(
        Keywords::DOUBLE_STRIKE
            .union(Keywords::HASTE)
            .union(Keywords::VIGILANCE),
    )
    .abilities(&[
        Ability::mana(
            Cost::of(mana("{G}"), &[CostPart::TAP]),
            ManaSet::any_color(3),
        )
        .exhaust(),
        Ability::activated(Cost::of(mana("{U}"), &[CostPart::TAP]))
            .effect(&draw(you(), 3))
            .exhaust(),
        Ability::activated(Cost::of(mana("{R}"), &[CostPart::TAP]))
            .target(&TargetSpec::any_target())
            .effect(&deal_damage_to_any_target(3))
            .exhaust(),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LOOT: &str = Card::LootThePathfinder;
    const ISLAND: &str = Card::Island;
    const MOUNTAIN: &str = Card::Mountain;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Loot exhausts to deal 3 damage for {R} and a tap")
            .battlefield(P0, &[LOOT, MOUNTAIN])
            .actions(&[
                ME.activates(LOOT, 2),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
                ME.tapped(LOOT, 1),
                ME.tapped(MOUNTAIN, 1),
            ]),
        Scenario::new("Loot exhausts to draw three in the opponent's turn")
            .battlefield(P0, &[LOOT, ISLAND])
            .library(P0, &[ISLAND, ISLAND, ISLAND, ISLAND])
            .library(P1, &[ISLAND, ISLAND])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::Upkeep),
                THEM.passes(),
                // Neither player could do anything but pass: it resolves at once.
                ME.activates(LOOT, 1),
                ME.has_cards(Zone::Hand, 3),
                ME.tapped(LOOT, 1),
            ]),
    ];
}
