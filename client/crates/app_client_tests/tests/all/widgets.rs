//! The widgets of the flat layer (docs/vellum-3d.md, "The flat layer"): buttons drawn in their
//! states, a label that shrinks to fit its button, the icon button's size, a slider that a
//! drag sets, a context menu and its submenu kept inside the window, the keys in a menu, a
//! tooltip that waits for the pointer to rest, and a long list that scrolls.

use app_client::Input;
use app_client::command::Request;
use app_client::settings::Setting;
use app_screens::screens::settings::Message as SettingsMessage;
use game_hud::prompts::bar::Message as BarMessage;
use game_table::table::Window;
use game_table::words::{describe_key, english};
use glam::Vec2;
use kit_base::tokens::{color, gradient, size, type_style};
use kit_frame::frame::{Frame, Material, RADIAL, Role, StateBits, Wake};
use kit_probe::agent::Rule;
use kit_probe::agent::checks::{anchors_hold, minimum_sizes, on_screen, reachable, text_fits};
use kit_ui::element::Action;
use kit_ui::element::{Gradient, row, text};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{IconCell, Insets, Key, KeyCode, KeyPhase, Modifiers, PointerPhase, Size};
use kit_ui::layout::{Layer, Navigation};
use kit_ui::widgets::{self, MenuGroup, MenuRow, icons};

use super::flat_layer::{
    centre, client, context, deciding, edges, fill_glyphs, find, pointer, prompt, write_layer,
};

/// When the prompt bar has faded in, in the nanoseconds `Client::frame` takes: before then its
/// colors are faded.
const OPEN: u64 = 500_000_000;

/// The panel records of `frame`, in the order they were drawn.
fn panels(frame: &Frame) -> Vec<[u8; 4]> {
    (frame.draws.iter())
        .filter(|draw| draw.material == Material::Panel as u8)
        .map(|draw| draw.tint)
        .collect()
}

#[test]
fn a_disabled_button_is_drawn_faint_and_a_press_on_it_sends_nothing() {
    let mut client = client();
    let mut view = prompt("Pay {1}{U}");
    view.buttons[1].enabled = false;
    client.handle(deciding(view));
    client.frame(0);
    fill_glyphs(&mut client);
    let frame = client.frame(OPEN);
    let cancel = find(frame, Role::Button, "Cancel") as u32;
    assert!(
        frame.resolved[cancel as usize]
            .state
            .has(StateBits::DISABLED)
    );
    // The flat stone face and dim rim of `.button:disabled`, whatever the button's own style.
    assert!(panels(frame).contains(&color::DISABLED));
    // "Cancel" is six glyphs in the dim label color of `.button:disabled`, and the enabled
    // "Auto Pay" has none.
    let faint = (frame.draws.iter())
        .filter(|draw| draw.material == Material::Glyph as u8 && draw.tint == color::DISABLED_INK)
        .count();
    assert_eq!(faint, 6);
    let at = centre(frame, cancel as usize);
    client.handle(pointer(PointerPhase::Down, at));
    client.handle(pointer(PointerPhase::Up, at));
    assert_eq!(client.next_command(), None);
}

#[test]
fn a_primary_button_is_drawn_on_the_primary_gradient() {
    let mut client = client();
    client.handle(deciding(prompt("Pay {1}{U}")));
    client.frame(0);
    let frame = client.frame(OPEN);
    // "Auto Pay" is the prompt's primary button; "Cancel" is drawn as an ordinary one. Each is
    // drawn with a gradient record, whose entry holds its gradient's first stop.
    let first_stops: Vec<[u8; 4]> = (frame.draws.iter())
        .filter(|draw| draw.material == Material::Gradient as u8)
        .map(|draw| {
            let entry = usize::from(draw.layer & (RADIAL - 1));
            frame.paints.table.gradients[entry].colors[0].to_le_bytes()
        })
        .collect();
    let first = |gradient: Gradient| gradient.stops()[0].color;
    let count = |color: [u8; 4]| first_stops.iter().filter(|&&stop| stop == color).count();
    assert_eq!(count(first(gradient::PRIMARY)), 1, "{first_stops:?}");
    assert_eq!(count(first(gradient::SECONDARY)), 1, "{first_stops:?}");
}

#[test]
fn a_label_too_long_for_its_button_shrinks_until_it_fits() {
    let label = "Cast Sublime Epiphany for its full cost";
    let mut layer = Layer::new();
    layer.show(Some(
        row()
            .name("dock")
            .child(widgets::primary(label).width(size::BUTTON_WIDTH)),
    ));
    let frame = write_layer(&mut layer, true);
    assert_eq!(text_fits(&frame, &context()), Vec::new());
    let lines: Vec<_> = frame.lines.iter().collect();
    assert_eq!(lines.len(), 1, "the label stays on one line");
    assert!(
        lines[0].size < type_style::BUTTON.size,
        "shrunk from {} to {}",
        type_style::BUTTON.size,
        lines[0].size
    );
    let button = find(&frame, Role::Button, label);
    let (left, _, right, _) = edges(&frame, button);
    assert!((right - left - size::BUTTON_WIDTH).abs() < 0.01);
}

#[test]
fn an_icon_button_is_44_points_square_and_passes_the_minimum_sizes_check() {
    let mut layer = Layer::new();
    layer.icons_mut().add(
        0,
        &[IconCell {
            icon: icons::GEAR,
            size: 22,
            rect: [0, 0, 44, 44],
            shadow: 0,
        }],
    );
    layer.show(Some(row().name("corner").child(
        widgets::icon_button(icons::GEAR, "Settings").on_press(SettingsMessage::Close),
    )));
    let frame = write_layer(&mut layer, true);
    let gear = find(&frame, Role::Button, "Settings");
    let (left, top, right, bottom) = edges(&frame, gear);
    assert!((right - left - 44.0).abs() < 0.01 && (bottom - top - 44.0).abs() < 0.01);
    let compact = kit_probe::agent::Context {
        size_class: crate::COMPACT,
        checks: crate::test_data::data()
            .profiles
            .for_size_class(crate::COMPACT)
            .checks,
        ..context()
    };
    assert_eq!(minimum_sizes(&frame, &compact), Vec::new());
    // The glyph is drawn 22 points square in the dim text color.
    let icon: Vec<_> = (frame.draws.iter())
        .filter(|draw| draw.material == Material::Icon as u8)
        .collect();
    assert_eq!(icon.len(), 1);
    assert_eq!(icon[0].tint, color::TEXT_DIM);
    // A button too small for a finger fails it.
    let mut layer = Layer::new();
    layer.show(Some(
        row().name("corner").child(
            widgets::icon_button(icons::GEAR, "Settings")
                .width(30.0)
                .on_press(SettingsMessage::Close),
        ),
    ));
    let frame = write_layer(&mut layer, true);
    let faults = minimum_sizes(&frame, &compact);
    assert_eq!(faults.len(), 1);
    assert_eq!(faults[0].rule, Rule::MinimumSizes);
}

/// In a phone window whose safe area differs on every side, the flat layer keeps an icon
/// button inside the safe area, at the size a finger can press, so the checks given the same
/// insets find nothing; narrowed to 43 points it fails "phone sizes" alone.
#[test]
fn an_icon_button_in_an_inset_compact_window_stays_inside_the_safe_area() {
    let safe_area = Insets {
        top: 44.0,
        right: 20.0,
        bottom: 34.0,
        left: 12.0,
    };
    let size = Size {
        width: 375.0,
        height: 647.0,
    };
    let compact = kit_probe::agent::Context {
        size_class: crate::COMPACT,
        checks: crate::test_data::data()
            .profiles
            .for_size_class(crate::COMPACT)
            .checks,
        size,
        safe_area,
        ..context()
    };
    let frame_of = |width: f32| {
        let mut layer = Layer::new();
        layer.resize(Window {
            size_class: None,
            size,
            scale: 3.0,
            safe_area,
        });
        layer.show(Some(
            row().name("corner").child(
                widgets::icon_button(icons::GEAR, "Settings")
                    .width(width)
                    .on_press(SettingsMessage::Close),
            ),
        ));
        write_layer(&mut layer, true)
    };
    let frame = frame_of(44.0);
    let gear = find(&frame, Role::Button, "Settings");
    let (left, top, right, bottom) = edges(&frame, gear);
    assert!(
        left >= 12.0 && top >= 44.0 && right <= 355.0 && bottom <= 613.0,
        "the button is at {left},{top} to {right},{bottom}"
    );
    assert_eq!(on_screen(&frame, &compact), Vec::new());
    assert_eq!(minimum_sizes(&frame, &compact), Vec::new());
    let narrow = frame_of(compact.checks.target_points - 1.0);
    assert_eq!(on_screen(&narrow, &compact), Vec::new());
    let faults = minimum_sizes(&narrow, &compact);
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert_eq!(faults[0].rule, Rule::MinimumSizes);
}

#[test]
fn dragging_a_slider_to_its_middle_sets_the_level_to_50() {
    let mut client = client();
    client.frame(0);
    let music = Setting::Music(35);
    (client.layer_mut()).show(Some(row().name("sound").child(widgets::slider(
        "Music",
        music.level().unwrap(),
        SettingsMessage::Change(music),
    ))));
    let frame = client.frame(1);
    let slider = find(frame, Role::Slider, "Music");
    let (left, _, right, _) = edges(frame, slider);
    let middle = centre(frame, slider);
    // The frames ask the host for the screen's music; that is not what this test is about.
    while client.next_request().is_some() {}
    // Going down on the thumb, at 35, changes nothing.
    let thumb = size::SLIDER_THUMB;
    let at_35 = Vec2::new(left + thumb / 2.0 + (right - left - thumb) * 0.35, middle.y);
    client.handle(pointer(PointerPhase::Down, at_35));
    assert_eq!(client.next_request(), None);
    client.handle(pointer(PointerPhase::Move, middle));
    client.handle(pointer(PointerPhase::Up, middle));
    let saved = std::iter::from_fn(|| client.next_request()).find_map(|request| match request {
        Request::SaveSettings(settings) => Some(settings.music),
        _ => None,
    });
    assert_eq!(saved, Some(50));
    assert_eq!(client.next_command(), None);
}

#[test]
fn a_focused_slider_moves_by_5_under_the_arrow_keys_and_is_drawn_held_while_pressed() {
    let mut client = client();
    client.frame(0);
    (client.layer_mut()).show(Some(row().name("sound").child(widgets::slider(
        "Effects",
        100,
        SettingsMessage::Change(Setting::Effects(100)),
    ))));
    let frame = client.frame(1);
    let slider = find(frame, Role::Slider, "Effects");
    let (_, _, right, _) = edges(frame, slider);
    let end = Vec2::new(right, centre(frame, slider).y);
    // The frames ask the host for the screen's music; that is not what this test is about.
    while client.next_request().is_some() {}
    // A press at the end, where the level already is, takes the focus and holds the slider.
    client.handle(pointer(PointerPhase::Down, end));
    let frame = client.frame(2);
    let state = frame.resolved[find(frame, Role::Slider, "Effects")].state;
    assert!(state.has(StateBits::FOCUSED) && state.has(StateBits::HELD));
    assert!(state.has(StateBits::HOVERED));
    client.handle(pointer(PointerPhase::Up, end));
    assert_eq!(client.next_request(), None);
    let arrow = |code| {
        Input::Device(DeviceInput::Key(Key {
            code,
            phase: KeyPhase::Down,
            modifiers: Modifiers::default(),
        }))
    };
    // The left key takes the level down a step. The slider shown here stays at 100, where the
    // right key has nowhere to go on it: it saves nothing, and goes on to move the focus to
    // the nearest target, so it is pressed last.
    client.handle(arrow(KeyCode::ArrowLeft));
    assert_eq!(
        client.next_request(),
        Some(Request::SaveSettings(app_client::settings::Settings {
            effects: 95,
            ..app_client::settings::Settings::default()
        }))
    );
    while client.next_request().is_some() {}
    client.handle(arrow(KeyCode::ArrowRight));
    assert_eq!(client.next_request(), None);
}

#[derive(Clone, Debug, PartialEq)]
struct ChooseItem(String);

/// A key going down, with no modifiers held.
fn key(code: KeyCode) -> Key {
    Key {
        code,
        phase: KeyPhase::Down,
        modifiers: Modifiers::default(),
    }
}

/// One group of rows with `labels`, the second of which opens a submenu if `submenu`.
fn groups(labels: &[&str], submenu: bool) -> Vec<MenuGroup> {
    let item = |label: &str| MenuRow {
        action: Some(Action::new(ChooseItem(label.to_owned()))),
        ..MenuRow::new(label)
    };
    let mut rows: Vec<MenuRow> = labels.iter().map(|label| item(label)).collect();
    if submenu {
        rows[1].submenu = vec![item("Face up"), item("Face down")];
    }
    vec![MenuGroup { rows }]
}

#[test]
fn a_context_menu_by_the_right_edge_stays_8_points_inside_and_its_submenu_opens_left() {
    let mut layer = Layer::new();
    let menu = widgets::menu("Island", "", &groups(&["Tap", "Play", "Exile"], true));
    // 4 points from the right edge of the 1440-point window.
    let at = Vec2::new(1436.0, 300.0);
    layer.show(Some(
        row().name("table").child(widgets::context_menu(at, menu)),
    ));
    let frame = write_layer(&mut layer, true);
    let panel = find(&frame, Role::List, "Island");
    let (left, top, right, bottom) = edges(&frame, panel);
    assert!((right - 1432.0).abs() < 0.01, "right edge at {right}");
    assert!(left >= 8.0 && top >= 8.0 && bottom <= 892.0);
    // No submenu is shown until its row is.
    assert!(
        frame
            .resolved
            .iter()
            .all(|element| frame.name(element.name) != "Face up")
    );
    let play = find(&frame, Role::MenuItem, "Play");
    layer.hover(Some(centre(&frame, play)), true);
    let frame = write_layer(&mut layer, true);
    let submenu = find(&frame, Role::List, "Play");
    let (sub_left, sub_top, sub_right, _) = edges(&frame, submenu);
    // There is no room on the menu's right, so the submenu stands on its left, level with
    // its row.
    assert!(sub_right <= left + 0.01, "{sub_right} is right of {left}");
    assert!(sub_left >= 8.0);
    let (_, row_top, _, _) = edges(&frame, find(&frame, Role::MenuItem, "Play"));
    assert!((sub_top - row_top).abs() < 0.01);
    let face_up = find(&frame, Role::MenuItem, "Face up");
    assert!(frame.resolved[face_up].interactive);
    // A press outside the menu and its submenu closes it; one on the submenu does not.
    assert!(!layer.outside_menu(centre(&frame, face_up), true));
    assert!(layer.outside_menu(Vec2::new(100.0, 100.0), true));
}

#[test]
fn down_twice_and_return_presses_the_third_row_of_a_menu() {
    let mut layer = Layer::new();
    let menu = widgets::menu("Island", "", &groups(&["Tap", "Untap", "Exile"], false));
    layer.show(Some(
        row()
            .name("table")
            .child(widgets::context_menu(Vec2::new(400.0, 300.0), menu)),
    ));
    // The menu opens with its first row focused, highlighted once navigation is shown.
    let frame = write_layer(&mut layer, true);
    let tap = &frame.resolved[find(&frame, Role::MenuItem, "Tap")];
    assert!(tap.state.has(StateBits::FOCUSED));
    assert!(
        frame
            .draws
            .iter()
            .all(|draw| draw.tint != color::MENU_ACTIVE)
    );
    layer.show_focus(true);
    let frame = write_layer(&mut layer, true);
    assert!(
        frame
            .draws
            .iter()
            .any(|draw| draw.tint == color::MENU_ACTIVE)
    );
    assert_eq!(
        layer.navigate(&key(KeyCode::ArrowDown), true),
        Navigation::Moved
    );
    assert_eq!(
        layer.navigate(&key(KeyCode::ArrowDown), true),
        Navigation::Moved
    );
    assert_eq!(
        layer.navigate(&key(KeyCode::Enter), true),
        Navigation::Press(Action::new(ChooseItem("Exile".to_owned())))
    );
    // Down from the last row goes round to the first, and Escape closes the menu.
    assert_eq!(
        layer.navigate(&key(KeyCode::ArrowDown), true),
        Navigation::Moved
    );
    assert_eq!(
        layer.navigate(&key(KeyCode::Enter), true),
        Navigation::Press(Action::new(ChooseItem("Tap".to_owned())))
    );
    assert_eq!(
        layer.close_press(true),
        Some(Action::new(kit_ui::layout::DismissMenu))
    );
}

#[test]
fn a_tooltip_shows_after_the_pointer_rests_500_ms_and_not_before() {
    let mut client = client();
    client.frame(0);
    let tooltip = client.data().flat.tooltip;
    (client.layer_mut()).show(Some(
        row()
            .name("dock")
            .child(widgets::tooltip("Undo the last action", "Undo", tooltip))
            .child(widgets::button("Undo").on_press(BarMessage::Undo)),
    ));
    let frame = client.frame(OPEN);
    let undo = find(frame, Role::Button, "Undo");
    let (_, undo_top, _, _) = edges(frame, undo);
    let on_undo = centre(frame, undo);
    client.handle(pointer(PointerPhase::Move, on_undo));
    let rested = 2 * OPEN;
    let shown = |frame: &Frame| {
        (frame.resolved.iter()).position(|element| frame.name(element.name) == "tooltip Undo")
    };
    assert_eq!(shown(client.frame(rested)), None);
    let due = rested + 500_000_000;
    assert_eq!(client.wake(), Wake::At(due));
    assert_eq!(shown(client.frame(due - 1)), None);
    let frame = client.frame(due);
    let tip = shown(frame).expect("the tooltip shows once the pointer has rested 500 ms");
    assert!(!frame.resolved[tip].interactive);
    // It stands above the button.
    let (_, _, _, tip_bottom) = edges(frame, tip);
    assert!(tip_bottom <= undo_top);
    assert!(anchors_hold(frame, &context()).is_empty());
    let mut displaced = frame.clone();
    for corner in &mut displaced.resolved[tip].corners {
        corner.y += 2.0;
    }
    let faults = anchors_hold(&displaced, &context());
    assert_eq!(faults.len(), 1);
    assert_eq!(faults[0].rule, Rule::RelationsHold);
    let midway = due + 60_000_000;
    let frame = client.frame(midway);
    let opacity = frame.resolved[shown(frame).expect("the tooltip is fading in")].opacity;
    assert!(opacity > 0.0 && opacity < 1.0);
    // It goes when the pointer leaves the button.
    client.handle(pointer(PointerPhase::Move, Vec2::new(10.0, 10.0)));
    assert_eq!(shown(client.frame(midway + 1)), None);

    client.handle(Input::Device(DeviceInput::ReduceMotion(true)));
    client.handle(pointer(PointerPhase::Move, on_undo));
    let rested = midway + OPEN;
    assert_eq!(shown(client.frame(rested)), None);
    let due = rested + 500_000_000;
    assert_eq!(client.wake(), Wake::At(due));
    assert_eq!(shown(client.frame(due - 1)), None);
    let frame = client.frame(due);
    let tip = shown(frame).expect("the tooltip keeps its delay with reduced motion");
    assert_eq!(frame.resolved[tip].opacity.to_bits(), 1.0_f32.to_bits());
}

#[test]
fn a_tooltip_uses_the_painted_box_of_its_scaled_target() {
    use kit_ui::element::Anchor;

    let mut client = client();
    client.frame(0);
    let tuning = client.data().flat.tooltip;
    let button = widgets::button("Undo").on_press(BarMessage::Undo);
    let mut dock = row()
        .name("scaled dock")
        .width(200.0)
        .height(100.0)
        .align_items(kit_ui::element::Align::Start)
        .child(widgets::tooltip("Undo the last action", "Undo", tuning))
        .child(button);
    dock.anchor = Some(Anchor::Point(Vec2::new(300.0, 250.0), Vec2::ZERO));
    dock.style.scale = 1.5;
    client.layer_mut().show(Some(row().child(dock)));
    let frame = client.frame(OPEN);
    let on_undo = centre(frame, find(frame, Role::Button, "Undo"));
    client.handle(pointer(PointerPhase::Move, on_undo));
    client.frame(2 * OPEN);
    let frame = client.frame(2 * OPEN + tuning.delay_ns());
    let undo = find(frame, Role::Button, "Undo");
    let tip = find(frame, Role::Text, "tooltip Undo");
    let (_, undo_top, _, _) = edges(frame, undo);
    let (_, _, _, tip_bottom) = edges(frame, tip);
    assert!((tip_bottom + tuning.gap - undo_top).abs() < 0.01);
    assert!((centre(frame, tip).x - centre(frame, undo).x).abs() < 0.01);
    assert!(anchors_hold(frame, &context()).is_empty());
}

#[test]
fn a_50_row_list_in_a_short_box_is_on_screen_and_reachable_with_only_its_visible_rows_interactive()
{
    let mut layer = Layer::new();
    let rows = (0..50).map(|n| text(&format!("Entry {n}")).on_press(BarMessage::Undo));
    layer.show(Some(
        row()
            .name("log panel")
            .child(widgets::list("Log", rows).height(200.0).width(300.0)),
    ));
    // After the screen has faded in.
    layer.tick(0);
    layer.tick(OPEN);
    let frame = write_layer(&mut layer, true);
    assert_eq!(on_screen(&frame, &context()), Vec::new());
    assert_eq!(reachable(&frame, &context()), Vec::new());
    let list = find(&frame, Role::List, "Log");
    let (_, top, _, bottom) = edges(&frame, list);
    let interactive: Vec<_> = (frame.resolved.iter())
        .filter(|element| element.role == Role::Text && element.interactive)
        .collect();
    assert!(!interactive.is_empty() && interactive.len() < 50);
    for element in interactive {
        let (_, row_top, _, row_bottom) = edges(&frame, element_index(&frame, element));
        assert!(row_bottom > top && row_top < bottom);
    }
}

/// The index of `element` in `frame`'s resolved elements.
fn element_index(frame: &Frame, element: &kit_frame::frame::Resolved) -> usize {
    (frame.resolved.iter())
        .position(|each| each.id == element.id)
        .expect("the element is in the frame")
}

#[test]
fn a_key_hint_is_written_as_shortcuts_ts_describes_it() {
    assert_eq!(describe_key(&english(), "Cmd+Shift+Z", true), "Shift+Cmd+Z");
    assert_eq!(
        describe_key(&english(), "Cmd+Shift+Z", false),
        "Ctrl+Shift+Z"
    );
    assert_eq!(
        describe_key(&english(), "Ctrl+Option+K", true),
        "Ctrl+Option+K"
    );
    assert_eq!(describe_key(&english(), "Hyper+K", true), "");
}
