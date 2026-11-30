//! Moments of games that players saved with the app's bug button, replayed from their capture
//! stories under `game_table/stories`, each checked for what the player reported. The generic
//! interface checks cannot express these observations, including card grouping and contrast.

use app_client::driver::{Page, Recording};
use beryl_protocol::protocol::{RowName, Side, ZoneName};
use game_probe::story::{Body, Story};
use game_table::table::Place;
use kit_frame::frame::{Frame, Role};
use kit_ui::input::Window;

/// The page of the capture story `name` at its moment, in a desktop window of the size and
/// scale the player had.
fn captured(name: &str) -> Page {
    let catalog = app_client::stories::embedded();
    let source = (catalog.iter())
        .find(|source| source.name == format!("story/game_table/{name}"))
        .unwrap_or_else(|| panic!("the {name} capture story"));
    let story = Story::parse(&source.text).unwrap();
    let size = story.header.window;
    let Body::Capture { capture, .. } = story.body else {
        panic!("{name} is a capture");
    };
    let mut page = Page::in_window(
        crate::test_data::data(),
        Recording(capture.messages.clone()).into(),
        capture.seat,
        Window {
            size,
            scale: capture.scale,
            ..Window::default()
        },
    )
    .unwrap();
    let at = format!("{}ms", capture.at / 1_000_000);
    page.seek(&at.parse().unwrap()).unwrap();
    page
}

/// The span from left to right of each card `frame` draws in the player's creatures row, from
/// the left.
fn your_creatures(frame: &Frame) -> Vec<(f32, f32)> {
    let row = Place::Card {
        zone: ZoneName::Battlefield,
        side: Side::You,
        row: Some(RowName::Creatures),
    };
    let mut spans: Vec<(f32, f32)> = (frame.resolved.iter())
        .filter(|element| element.role == Role::Card && Place::in_frame(element.place) == Some(row))
        .map(|element| {
            let xs = element.corners.map(|corner| corner.x);
            (
                xs.into_iter().fold(f32::MAX, f32::min),
                xs.into_iter().fold(f32::MIN, f32::max),
            )
        })
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    spans
}

/// The player controlled three Dandâns, two of them alike in everything the table shows, and
/// those two stood in one pile marked "×2". With fewer than seven creatures, each creature
/// stands on its own (UI Conventions, exception 5), so the three stand side by side.
#[test]
fn three_alike_creatures_stand_apart() {
    let mut page = captured("creatures-unpiled-below-seven");
    let spans = your_creatures(page.frame());
    assert_eq!(spans.len(), 3, "{spans:?}");
    assert!(
        spans.windows(2).all(|pair| pair[0].1 <= pair[1].0),
        "no creature covers another: {spans:?}"
    );
}

/// The generic interface checks cannot measure text contrast over a changing card face. The
/// captured catalog must draw an opaque selected face with enough contrast for its light text.
#[test]
fn selected_catalog_entry_stays_readable_over_a_card() {
    use kit_base::tokens::color;
    use kit_frame::frame::{Material, StateBits};

    let mut page = captured("catalog-selected-report");
    let frame = page.frame();
    assert!(
        (frame.resolved.iter()).any(|element| {
            element.role == Role::Button && element.state.has(StateBits::SELECTED)
        })
    );
    let face = (frame.draws.iter())
        .find(|draw| draw.material == Material::Panel as u8 && draw.tint == color::ENTRY_CHOSEN)
        .expect("the chosen entry's face is drawn")
        .tint;
    assert_eq!(face[3], 255, "the card cannot show through the face");
    let luminance = |rgb: [u8; 4]| {
        let linear = |channel: u8| {
            let s = f64::from(channel) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
    };
    let contrast = (luminance(color::TEXT) + 0.05) / (luminance(face) + 0.05);
    assert!(contrast >= 4.5, "selected text contrast is {contrast:.2}");
}
