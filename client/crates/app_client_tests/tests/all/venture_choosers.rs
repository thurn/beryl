//! A venture's choosers show dungeon cards, played from the views that bug reports saved:
//! "Choose a dungeon" draws a card in each dungeon's option, and "Choose a room" draws the
//! dungeon's card in each room's option, with the room's name over it. Before, each option was a
//! dim oval of words.
//!
//! The generic checks cannot tell this apart: a chooser's options that are only words, such as
//! learn's actions, rightly draw no card, and the frame does not say which options stand for a
//! card.

use app_client::driver::{Page, Recording};
use game_probe::story::{Body, Story};
use kit_frame::frame::{Frame, Role};
use kit_scene::hit::bounds;
use vellum_protocol::protocol::Side;

/// For each option of the chooser in `frame`, its name and whether a card face is drawn in it.
fn options(frame: &Frame) -> Vec<(String, bool)> {
    let faces: Vec<_> = (frame.resolved.iter())
        .filter(|element| element.opacity > 0.0 && frame.name(element.name) == "face")
        .map(bounds)
        .collect();
    let modes = (frame.resolved.iter())
        .find(|element| frame.name(element.name) == "modes")
        .map(bounds)
        .expect("the chooser is open");
    (frame.resolved.iter())
        .filter(|element| element.role == Role::Button && element.opacity > 0.0)
        .filter(|element| {
            let at = bounds(element);
            at.x >= modes.x
                && at.x + at.width <= modes.x + modes.width + 0.5
                && at.y >= modes.y
                && at.y + at.height <= modes.y + modes.height + 0.5
        })
        .map(|element| {
            let at = bounds(element);
            let shows_face = faces.iter().any(|face| {
                face.x >= at.x - 0.5
                    && face.x + face.width <= at.x + at.width + 0.5
                    && face.y >= at.y - 0.5
                    && face.y + face.height <= at.y + at.height + 0.5
            });
            (frame.name(element.name).to_owned(), shows_face)
        })
        .collect()
}

/// Plays the capture story `source` until it comes to rest, and runs `check` on its last
/// frame. The capture's card records hold the dungeons, so their faces are known.
fn at_rest(source: &str, story: &str, check: impl FnOnce(&Frame)) {
    let Body::Capture { capture, .. } = Story::parse(source).expect("the story parses").body else {
        panic!("{story} is a capture story");
    };
    let size = kit_ui::input::Size {
        width: 1728.0,
        height: 1117.0,
    };
    let mut page = Page::new(
        crate::test_data::data(),
        Recording(capture.messages).into(),
        Side::YOU,
        size,
    )
    .expect("the views can be read")
    .named(story);
    page.still();
    check(page.frame());
}

#[test]
fn choose_a_dungeon_shows_each_dungeons_card() {
    at_rest(
        include_str!("../../../game_table/stories/dungeon-chooser-shows-cards.story"),
        "dungeon-chooser-shows-cards",
        |frame| {
            let faced = |name: &str| (name.to_owned(), true);
            assert_eq!(
                options(frame),
                vec![
                    faced("Lost Mine of Phandelver (4 rooms)"),
                    faced("Dungeon of the Mad Mage (7 rooms)"),
                    faced("Tomb of Annihilation (3–4 rooms)"),
                ]
            );
        },
    );
}

#[test]
fn choose_a_room_shows_the_dungeons_card_under_each_rooms_name() {
    at_rest(
        include_str!("../../../game_table/stories/room-chooser-shows-dungeon-card.story"),
        "room-chooser-shows-dungeon-card",
        |frame| {
            let options = options(frame);
            assert_eq!(options.len(), 2, "{options:?}");
            assert!(options.iter().all(|(_, faced)| *faced), "{options:?}");
            for room in ["Goblin Lair", "Mine Tunnels"] {
                assert!(
                    (frame.resolved.iter()).any(|element| frame.name(element.name) == room),
                    "the chooser writes {room} over its card"
                );
            }
        },
    );
}
