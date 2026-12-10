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
