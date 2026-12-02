//! The rooms of a dungeon and the condition of having completed one, against Oracle text.

use crate::prelude::{Ability, Condition, Players, Room, Trigger, draw, if_then, scry, you};
use crate::render::render_ability;

/// Lost Mine of Phandelver's topmost room, whose arrows point to two rooms.
#[test]
fn a_room_renders_its_name_its_effect_and_where_it_leads() {
    static ABILITY: Ability = Ability::room(&Trigger::room(&Room::new(
        "Cave Entrance",
        &["Goblin Lair", "Mine Tunnels"],
    )))
    .effect(&scry(you(), 1));
    assert_eq!(
        render_ability(&ABILITY),
        "Cave Entrance — Scry 1. (Leads to: Goblin Lair, Mine Tunnels)"
    );
}

/// Lost Mine of Phandelver's bottommost room, which leads nowhere.
#[test]
fn the_bottommost_room_says_no_arrows() {
    static ABILITY: Ability = Ability::room(&Trigger::room(&Room::new("Temple of Dumathoin", &[])))
        .effect(&draw(you(), 1));
    assert_eq!(
        render_ability(&ABILITY),
        "Temple of Dumathoin — Draw a card."
    );
}

/// "If you've completed a dungeon", as Caves of Chaos Adventurer reads it.
#[test]
fn having_completed_a_dungeon_renders_as_a_condition() {
    static ABILITY: Ability = Ability::spell().effect(&if_then(
        Condition::CompletedDungeon(Players::You),
        &draw(you(), 1),
    ));
    assert_eq!(
        render_ability(&ABILITY),
        "If you've completed a dungeon, draw a card."
    );
}
