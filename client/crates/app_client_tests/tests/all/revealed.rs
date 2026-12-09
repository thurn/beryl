//! The Revealed Cards pile replayed from a bug report's capture: in a shared-deck game, the
//! opponent took a free mulligan after the player had kept, so the opponent's hand was revealed
//! and then shuffled back into the shared library. The seven faces stayed in the pile into turn
//! 1, where they read as the opponent's new hand shown face up.
//!
//! This uses a focused native integration test because no generic interface check can express
//! it. A frame has no element for a card inside a library, so no frame check can tell a face
//! revealed before its card went into the library, which must leave the pile, from the face of
//! a face-down permanent revealed as it goes there, which must stay (UI Conventions, "A card
//! turning face up").

use std::str::FromStr;

use app_client::driver::{Duration, Moment, Page, Recording};
use game_probe::story::{Body, Story};
use kit_frame::frame::{Frame, REVEALED_FACE, Role};
use kit_ui::input::Size;
use vellum_protocol::protocol::Side;

/// The report's window.
const WINDOW: Size = Size {
    width: 1728.0,
    height: 1117.0,
};

/// The slots of the opponent's revealed hand, in the order they were revealed.
const REVEALED: [u32; 7] = [264, 272, 270, 274, 268, 262, 266];

/// The faces drawn in the Revealed Cards pile, by slot.
fn faces(frame: &Frame) -> Vec<u32> {
    (frame.resolved.iter())
        .filter(|element| element.role == Role::Card && element.id.0 >= REVEALED_FACE)
        .map(|element| element.id.0 - REVEALED_FACE)
        .collect()
}

#[test]
fn a_free_mulligans_revealed_hand_leaves_the_pile_as_it_goes_back_into_the_library() {
    let catalog = app_client::stories::embedded();
    let story = (catalog.iter())
        .find(|source| source.name == "story/game_table/free-mulligan-reveal-put-away")
        .expect("the bug report's story");
    let Body::Capture { capture, .. } = Story::parse(&story.text).unwrap().body else {
        panic!("the story is a capture");
    };
    let mut page = Page::new(
        crate::test_data::data(),
        Recording(capture.messages).into(),
        Side::You,
        WINDOW,
    )
    .expect("the capture can be read");

    // While the free mulligan's reveal plays, before the hand goes back, the pile holds the
    // whole hand.
    page.seek(&Moment::from_str("2400ms").unwrap()).unwrap();
    let mut shown = faces(page.frame());
    shown.sort_unstable();
    let mut expected = REVEALED.to_vec();
    expected.sort_unstable();
    assert_eq!(shown, expected, "the revealed hand is held up");
    page.press("button \"Revealed Cards\"");
    page.step(Duration::from_millis(16));
    page.find("region \"Crystal Spray #262\"");

    // At the reported moment, turn 1's first decision, the pile, its pill and its viewer are
    // gone.
    page.seek(&Moment::from_str("end").unwrap()).unwrap();
    page.still();
    assert_eq!(faces(page.frame()), Vec::<u32>::new(), "no face is left");
    assert!(page.try_find("button \"Revealed Cards\"").is_err());
    assert!(page.try_find("region \"Crystal Spray #262\"").is_err());
}
