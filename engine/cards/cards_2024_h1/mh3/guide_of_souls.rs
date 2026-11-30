// Generated from the card store by `just card header`: notes go below the end marker.
//! Guide of Souls {W}
//! Creature — Human Cleric, 1/2
//!
//! Whenever another creature you control enters, you gain 1 life and get {E} (an energy counter).
//! Whenever you attack, you may pay {E}{E}{E}. When you do, put two +1/+1 counters and a flying
//! counter on target attacking creature. It becomes an Angel in addition to its other types.
// End of the generated card header.

use crate::prelude::*;

// The attack ability needs the attacking-creature target filter in
// `data/card-escalations.json`.
pub static CARD: CardDef = Printed::GuideOfSouls
    .abilities(&[Ability::triggered(&Trigger::of(
        TriggerEvent::Enters,
        beryl_card::Subject::Another(creature_you_control()),
    ))
    .effect(&sequence(&[
        gain_life(you(), 1),
        add_player_counters(you(), CounterKind::Energy, 1),
    ]))])
    .card();
