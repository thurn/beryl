//! Moments of games that players saved with the app's bug button, replayed from their capture
//! stories under `game_table/stories`, each checked for what the player reported. The generic
//! interface checks cannot express these observations, including card grouping and contrast.

use app_client::driver::{Page, Recording};
use beryl_protocol::protocol::{RowName, Side, ZoneName};
use beryl_protocol::testing::ScriptBuilder;
use game_probe::story::{Body, Story};
use game_table::table::Place;
use kit_frame::frame::{ElementId, Frame, Role};
use kit_scene::hit::hit;
use kit_ui::input::{PointerPhase, Window};

use super::flat_layer::centre;
use super::touch::{client_in, finger, inspected, tap};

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

/// The replay's row-overlap check covers the layout. Real touch input checks that the
/// rightmost Island, where the orb used to stand, still opens the inspector both ways.
#[test]
fn the_land_beside_the_life_orb_can_be_tapped_and_held() {
    const MS: u64 = 1_000_000;

    let source = include_str!("../../../game_table/stories/phone-life-orb-land-clearance.story");
    let story = Story::parse(source).expect("the report story parses");
    let Body::Replay(messages) = story.body else {
        panic!("the report story replays");
    };
    let mut update = Recording(messages).views().unwrap().pop().unwrap();
    update.view.script = Some(ScriptBuilder::reset().build());
    let mut client = client_in(update, story.header.window, story.safe_area.unwrap());
    let zoom = client.data().pointer.touch.zoom_ms;
    let frame = client.frame(16 * MS);
    let island = frame
        .resolved
        .iter()
        .position(|element| element.id == ElementId(258) && element.role == Role::Card)
        .expect("the rightmost tapped Island");
    let at = centre(frame, island);
    let picked = hit(frame, at).expect("the Island can be hit at its centre");
    assert_eq!(picked as usize, island);

    client.handle(finger(1, PointerPhase::Down, at));
    client.frame(32 * MS);
    let held = client.frame((32 + zoom) * MS);
    assert_eq!(inspected(held).as_deref(), Some("Island"));
    client.handle(finger(1, PointerPhase::Up, at));
    assert_eq!(inspected(client.frame((48 + zoom) * MS)), None);

    tap(&mut client, 1, at);
    let tapped = client.frame((64 + zoom) * MS);
    assert_eq!(inspected(tapped).as_deref(), Some("Island"));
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
