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

/// The Undercity's last room: "a creature card from among them" picks among the revealed cards
/// that are creature cards ([`crate::Objects::Matching`]), and the card picked enters with
/// counters.
#[test]
fn a_card_put_from_among_revealed_cards_renders_as_the_room_says() {
    use crate::prelude::{
        Duration, Keywords, Modification, Place, Prompt, Purpose, PutOnto, choose, creature,
        matching, modify, put_onto_battlefield, reveal, sequence, shuffle, those, top_of_library,
    };
    use crate::{CounterKind, Objects};
    static TOP_TEN: Objects = top_of_library(&Players::You, 10);
    static THRONE: Ability =
        Ability::room(&Trigger::room(&Room::new("Throne of the Dead Three", &[]))).effect(
            &sequence(&[
                reveal(TOP_TEN),
                choose(
                    you(),
                    matching(&TOP_TEN, creature()),
                    Prompt::new(Purpose::Look)
                        .most(1)
                        .places(Place::Battlefield, Place::None),
                ),
                put_onto_battlefield(&PutOnto {
                    objects: those(),
                    under: None,
                    tapped: false,
                    linked: false,
                    attacking: None,
                    counters: Some((CounterKind::PlusOne, 3)),
                }),
                modify(
                    those(),
                    &[Modification::AddKeywords(Keywords::HEXPROOF)],
                    Duration::UntilYourNextTurn,
                ),
                shuffle(you()),
            ]),
        );
    assert_eq!(
        render_ability(&THRONE),
        "Throne of the Dead Three — Reveal the top ten cards of your library. Put a creature \
         card from among them onto the battlefield with three +1/+1 counters on it. It gains \
         hexproof until your next turn. Then shuffle."
    );
}
