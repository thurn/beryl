//! Predict's captured card-name prompt exercises the wheel and the work of painting its rows.

use app_client::command::SessionCommand;
use app_client::driver::Recording;
use app_client::{Client, Config, Input};
use game_probe::story::{Body, Story};
use glam::Vec2;
use kit_frame::frame::{Frame, Material, Role};
use kit_ui::input::{
    Button, Input as DeviceInput, Insets, Modifiers, Pointer, PointerKind, PointerPhase,
    TextChange, Tier,
};
use vellum_protocol::prompt::Click;

use super::flat_layer::{centre, fill_glyphs, find, pointer};

const NEW_ROW: &str = "Chart a Course";
const WHEEL_POINT: Vec2 = Vec2::new(876.0, 392.0);
const TICK: u64 = 8_333_333;

fn wheel(dy: f32) -> Input {
    Input::Device(DeviceInput::Pointer(Pointer {
        id: 0,
        kind: PointerKind::Mouse,
        phase: PointerPhase::Wheel,
        position: WHEEL_POINT,
        button: Button::None,
        wheel: Vec2::new(0.0, dy),
        modifiers: Modifiers::default(),
    }))
}

fn captured_predict() -> Client {
    let story = Story::parse(include_str!(
        "../../../game_table/stories/predict-catalog-scroll.story"
    ))
    .expect("the Predict capture parses");
    let Body::Capture { capture, .. } = story.body else {
        panic!("the Predict story is a capture");
    };
    let update = Recording(capture.messages).views().unwrap().pop().unwrap();
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.set_looking(true);
    client.handle(Input::Device(DeviceInput::Surface {
        size: story.header.window,
        scale: capture.scale,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Device(DeviceInput::Tier(Tier::Enhanced)));
    client.handle(Input::Update(Box::new(update)));
    client.frame(0);
    fill_glyphs(&mut client);
    client.frame(TICK);
    while client.next_command().is_some() {}
    client
}

/// Counts glyph records written for the catalog rows, using draw ownership from the frame.
/// The generic interface checks cannot measure the paint submitted for rows outside a clip.
fn catalog_glyphs(frame: &Frame) -> usize {
    let list = find(frame, Role::List, "entries");
    frame
        .draws
        .iter()
        .zip(&frame.owners)
        .filter(|(draw, owner)| {
            draw.material == Material::Glyph as u8
                && frame
                    .resolved
                    .get(**owner as usize)
                    .is_some_and(|element| element.parent as usize == list)
        })
        .count()
}

#[test]
fn catalog_scroll_paints_the_visible_names_and_keeps_rows_pressable() {
    let mut client = captured_predict();
    let mut now = 2 * TICK;
    let idle = client.frame(now);
    let row = find(idle, Role::Button, NEW_ROW);
    let start = centre(idle, row);
    assert!(!idle.resolved[row].interactive);
    let mut glyphs = vec![catalog_glyphs(idle)];

    for (dy, offset) in [(-80.0, 80.0), (-80.0, 160.0), (80.0, 80.0), (80.0, 0.0)] {
        client.handle(wheel(dy));
        now += TICK;
        client.prepare(now);
        let frame = client.frame(now);
        let row = find(frame, Role::Button, NEW_ROW);
        assert!((centre(frame, row).y - (start.y - offset)).abs() < 0.01);
        assert_eq!(frame.resolved[row].interactive, offset > 0.0);
        assert_eq!((frame.work.layout_nodes, frame.work.text_runs), (0, 0));
        glyphs.push(catalog_glyphs(frame));
    }
    assert!(client.next_command().is_none());

    // Filtering after the round trip can expose the same row on its own.
    client.handle(Input::Device(DeviceInput::Text(TextChange::Insert(
        "chart".to_owned(),
    ))));
    now += TICK;
    let frame = client.frame(now);
    let row = find(frame, Role::Button, NEW_ROW);
    assert!(frame.resolved[row].interactive);
    assert!(!frame.resolved.iter().any(|element| {
        element.role == Role::Button && frame.name(element.name) == "Memory Lapse"
    }));
    client.handle(Input::Device(DeviceInput::Text(TextChange::Replace(
        String::new(),
    ))));
    client.frame(now + TICK);
    client.handle(wheel(-80.0));
    client.handle(wheel(-80.0));
    let frame = client.frame(now + 2 * TICK);
    let at = centre(frame, find(frame, Role::Button, NEW_ROW));
    client.handle(pointer(PointerPhase::Down, at));
    client.handle(pointer(PointerPhase::Up, at));
    assert!(matches!(
        client.next_command(),
        Some(SessionCommand::Click(request)) if request.click == Click::Entry { index: 8 }
    ));
    assert!(client.next_command().is_none());

    println!("Catalog glyph records at rest, down twice, and back up twice: {glyphs:?}");
    assert!(
        glyphs.iter().all(|&count| (1..=150).contains(&count)),
        "only visible catalog glyphs should be painted"
    );
}
