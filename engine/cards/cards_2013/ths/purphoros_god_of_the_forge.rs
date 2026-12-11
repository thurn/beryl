// Generated from the card store by `just card header`: notes go below the end marker.
//! Purphoros, God of the Forge {3}{R}
//! Legendary Enchantment Creature — God, 6/5
//!
//! Indestructible
//! As long as your devotion to red is less than five, Purphoros isn't a creature.
//! Whenever another creature you control enters, Purphoros deals 2 damage to each opponent.
//! {2}{R}: Creatures you control get +1/+0 until end of turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PurphorosGodOfTheForge
    .keywords(Keywords::INDESTRUCTIBLE)
    .abilities(&[
        not_creature_below_devotion(Colors::RED, 5),
        Ability::triggered(&Trigger::of(
            TriggerEvent::Enters,
            vellum_card::Subject::Another(creature_you_control()),
        ))
        .effect(&deal_damage_to(each_opponent(), 2)),
        Ability::activated(Cost::mana(mana("{2}{R}"))).effect(&modify(
            permanents(creature_you_control()),
            &[Modification::ModifyPt(1, 0)],
            Duration::EndOfTurn,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const PURPHOROS: &str = Card::PurphorosGodOfTheForge;

    /// The bonus of "{2}{R}: Creatures you control get +1/+0 until end of turn" ends with the
    /// turn: in the opponent's turn the creature is back to its 2/1.
    pub const SCENARIOS: &[Scenario] =
        &[Scenario::new("Purphoros's bonus lasts until end of turn")
            .battlefield(
                P0,
                &[
                    PURPHOROS,
                    Prop::Vanilla,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                ],
            )
            .actions(&[
                advance_to(1, TurnStep::PrecombatMain),
                ME.activates(PURPHOROS, 2),
                Resolve,
                ME.pt(Prop::Vanilla, 3, 1),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::Upkeep),
                ME.pt(Prop::Vanilla, 2, 1),
            ])];
}
