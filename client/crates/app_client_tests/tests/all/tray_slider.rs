//! The slider under a library search's fan, as Arena draws one under its search browser: a
//! line centred under the fan with a pill that stands where the fan is scrolled to. Dragging
//! the pill scrolls the fan, and scrolling the fan moves the pill.

use glam::Vec2;
use kit_frame::frame::{Frame, Role};
use kit_ui::input::{Input as DeviceInput, PointerPhase};
use vellum_protocol::prompt::{Lies, Purpose, ShapeBody};
use vellum_protocol::protocol::{Side, ZoneName};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder};

use super::flat_layer::{client, edges, find, pointer};
use super::prompts::{deciding, prompt};

/// A millisecond, in the nanoseconds `Client::frame` takes.
const MS: u64 = 1_000_000;

/// The left, top, right and bottom of the element named `name` with `role`.
fn sides(frame: &Frame, role: Role, name: &str) -> (f32, f32, f32, f32) {
    edges(frame, find(frame, role, name))
}

#[test]
fn dragging_the_fan_slider_scrolls_the_library_search_and_scrolling_moves_it() {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let tray: Vec<_> = (0..40)
        .map(|index| (builder.card(ZoneName::Library, Side::YOU, &format!("Card {index}"))).slot)
        .collect();
    let mut search = prompt(
        Purpose::Move,
        "Choose a card.",
        Vec::new(),
        ShapeBody::Pick {
            tray,
            least: 1,
            most: 1,
            picked: Vec::new(),
            warned: Vec::new(),
            blocked: Vec::new(),
        },
    );
    search.from = Some(Lies {
        player: Side::YOU,
        zone: ZoneName::Library,
    });
    let mut client = client();
    client.handle(app_client::Input::Update(Box::new(builder.update())));
    client.frame(0);
    client.handle(deciding(&builder, search, Vec::new()));
    client.frame(MS);
    client.frame(5_000 * MS);
    client.frame(10_000 * MS);
    let scroll = client.table().tray_scroll(0).expect("forty cards scroll");
    let frame = client.frame(10_000 * MS);
    let (left, top, right, bottom) = sides(frame, Role::Slider, "fan slider");
    let region = scroll.region;
    // The slider is placed from the fan's cards, not its region, which reaches further below
    // the cards on some prompts than on others.
    let cards = (0..frame.resolved.len())
        .filter(|&index| frame.resolved[index].role == Role::Card)
        .map(|index| edges(frame, index))
        .filter(|&(l, t, r, b)| {
            let (x, y) = (f32::midpoint(l, r), f32::midpoint(t, b));
            (region.x..region.x + region.width).contains(&x)
                && (region.y..region.y + region.height).contains(&y)
        });
    let lowest = cards.map(|(_, _, _, b)| b).fold(f32::MIN, f32::max);
    assert!(lowest > region.y, "the fan's cards are in the frame");
    assert!(
        top >= lowest - 1.0,
        "the slider lies under the fan: its top {top}, the cards' bottom {lowest}, {region:?}"
    );
    assert!(
        (f32::midpoint(left, right) - (region.x + region.width / 2.0)).abs() < 1.0,
        "the slider is centred under the fan"
    );
    let (thumb_left, _, thumb_right, _) = sides(frame, Role::Region, "thumb");
    assert!(
        (thumb_left - left).abs() < 1.0,
        "the pill starts at the left end"
    );

    // Drag the pill all the way right: the fan scrolls to its end.
    let y = f32::midpoint(top, bottom);
    let grab = Vec2::new(f32::midpoint(thumb_left, thumb_right), y);
    client.handle(pointer(PointerPhase::Down, grab));
    client.handle(pointer(PointerPhase::Move, Vec2::new(right + 50.0, y)));
    client.handle(pointer(PointerPhase::Up, Vec2::new(right + 50.0, y)));
    client.frame(10_001 * MS);
    let scrolled = client.table().tray_scroll(0).unwrap();
    let frame = client.frame(10_001 * MS);
    assert!(
        (scrolled.offset - scrolled.limit).abs() < 0.5,
        "the fan scrolled to its end: {scrolled:?}"
    );
    let (_, _, thumb_right, _) = sides(frame, Role::Region, "thumb");
    assert!(
        (thumb_right - right).abs() < 1.0,
        "the pill stands at the right end"
    );

    // Roll the wheel over the fan back to its start: the pill follows.
    let Some(DeviceInput::Pointer(mut wheel)) = (match pointer(
        PointerPhase::Wheel,
        Vec2::new(
            region.x + region.width / 2.0,
            region.y + region.height / 2.0,
        ),
    ) {
        app_client::Input::Device(device) => Some(device),
        _ => None,
    }) else {
        unreachable!("a pointer event");
    };
    wheel.wheel = Vec2::new(0.0, 100_000.0);
    client.handle(app_client::Input::Device(DeviceInput::Pointer(wheel)));
    client.frame(10_002 * MS);
    assert!(client.table().tray_scroll(0).unwrap().offset.abs() < f32::EPSILON);
    let frame = client.frame(10_002 * MS);
    let (thumb_left, _, _, _) = sides(frame, Role::Region, "thumb");
    assert!(
        (thumb_left - left).abs() < 1.0,
        "the pill is back at the left end"
    );
}
