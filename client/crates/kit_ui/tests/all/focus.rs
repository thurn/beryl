//! The focus order: Tab and Shift+Tab move the focus in tree order, and stay inside a sheet or
//! menu that holds the focus.

use kit_ui::element::{Element, column, row};
use kit_ui::layout::Layer;
use kit_ui::widgets::button;

/// A button named `name` whose press says its name.
fn pressable(name: &str) -> Element {
    button(name).name(name).on_press(name.to_owned())
}

/// The name the focused element's press says, as `pressable` gives it.
fn focused(layer: &Layer) -> Option<String> {
    let press = layer.focused_press(true)?;
    press.downcast_ref::<String>().cloned()
}

/// Presses Tab, or Shift+Tab if not `forward`, `times` times, and returns each element the
/// focus went to.
fn tab(layer: &mut Layer, forward: bool, times: usize) -> Vec<String> {
    (0..times)
        .map(|_| {
            layer.move_focus(forward, true);
            focused(layer).unwrap_or_default()
        })
        .collect()
}

fn screen(sheet: Option<Element>) -> Element {
    column()
        .name("screen")
        .child(pressable("one"))
        .child(
            row()
                .name("row")
                .child(pressable("two"))
                .child(pressable("three")),
        )
        .children(sheet)
}

#[test]
fn tab_moves_the_focus_in_tree_order_and_goes_round() {
    let mut layer = Layer::new();
    layer.show(Some(screen(None)));
    assert_eq!(tab(&mut layer, true, 4), ["one", "two", "three", "one"]);
    assert_eq!(tab(&mut layer, false, 2), ["three", "two"]);
}

#[test]
fn a_disabled_button_is_left_out() {
    let mut layer = Layer::new();
    let screen = column()
        .name("screen")
        .child(pressable("one"))
        .child(pressable("off").enabled(false))
        .child(pressable("two"));
    layer.show(Some(screen));
    assert_eq!(tab(&mut layer, true, 3), ["one", "two", "one"]);
}

#[test]
fn a_sheet_that_holds_the_focus_keeps_tab_inside_it() {
    let mut layer = Layer::new();
    layer.show(Some(screen(None)));
    assert_eq!(tab(&mut layer, true, 1), ["one"]);
    let sheet = column()
        .name("sheet")
        .holds_focus()
        .child(pressable("save"))
        .child(pressable("close"));
    layer.show(Some(screen(Some(sheet))));
    // The focus was outside the sheet, so Tab goes to its first element and then stays inside.
    assert_eq!(tab(&mut layer, true, 3), ["save", "close", "save"]);
    assert_eq!(tab(&mut layer, false, 2), ["close", "save"]);
    // Once the sheet closes, Tab moves through the whole screen again.
    layer.show(Some(screen(None)));
    assert_eq!(tab(&mut layer, true, 3), ["one", "two", "three"]);
}

#[test]
fn a_modal_screen_root_restricts_input_and_holds_focus_scope() {
    use glam::{Affine3A, Vec2};
    use kit_base::geometry::{Window, plane::ScreenPlane};
    use kit_frame::frame::{
        ElementId, Frame, FrameBuilder, NameRef, Place, Resolved, Role, StateBits,
    };
    use kit_ui::input::Tier;

    let mut layer = Layer::new();
    let window = Window::default();
    layer.resize(window);
    let modal = column()
        .name("settings")
        .modal()
        .holds_focus()
        .child(pressable("close"));
    layer.show(Some(modal));
    assert!(layer.pointer_modal(true));
    assert!(layer.focus_scope_root(true).is_some());

    let mut frame = Frame::with_capacity(64, 256, 4096);
    let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, crate::card());
    // A table card written before the flat layer starts out interactive.
    builder.resolved(
        "Island",
        Resolved {
            id: ElementId(1),
            parent: u32::MAX,
            role: Role::Card,
            place: Place::named("hand.yours"),
            name: NameRef::default(),
            pose: None,
            corners: [
                Vec2::new(10.0, 10.0),
                Vec2::new(110.0, 10.0),
                Vec2::new(110.0, 150.0),
                Vec2::new(10.0, 150.0),
            ],
            depth: 0.0,
            clip: None,
            opacity: 1.0,
            interactive: true,
            state: StateBits(0),
            face: None,
            count: 0,
            annotations: [NameRef::default(); 2],
        },
    );
    let plane = ScreenPlane::new(Affine3A::IDENTITY, window, 1.0, 1.0);
    layer.write(&mut builder, &plane, true);
    builder.finish();

    assert!(
        !frame.resolved[0].interactive,
        "cards written before a modal root screen stop being interactive"
    );
    let close = (frame.resolved.iter())
        .find(|element| frame.name(element.name) == "close")
        .expect("the modal screen's button is written");
    assert!(
        close.interactive,
        "controls inside the modal stay interactive"
    );
    // Pointer hit testing reaches controls inside the unanchored modal root screen.
    let center = (close.corners[0] + close.corners[2]) * 0.5;
    assert_eq!(
        layer
            .pointer_target(center, true, None)
            .map(|target| target.id),
        Some(close.id)
    );
}

#[test]
fn an_unanchored_modal_screen_child_restricts_input_on_table_cards() {
    use glam::{Affine3A, Vec2};
    use kit_base::geometry::{Window, plane::ScreenPlane};
    use kit_frame::frame::{
        ElementId, Frame, FrameBuilder, NameRef, Place, Resolved, Role, StateBits,
    };
    use kit_ui::input::Tier;

    let mut layer = Layer::new();
    let window = Window::default();
    layer.resize(window);
    let modal = column().name("panel").modal().child(pressable("close"));
    let screen = column()
        .name("screen")
        .child(pressable("other"))
        .child(modal);
    layer.show(Some(screen));
    assert!(layer.pointer_modal(true));

    let mut frame = Frame::with_capacity(64, 256, 4096);
    let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, crate::card());
    builder.resolved(
        "Item",
        Resolved {
            id: ElementId(1),
            parent: u32::MAX,
            role: Role::Card,
            place: Place::named("table.row"),
            name: NameRef::default(),
            pose: None,
            corners: [
                Vec2::new(166.0, 309.0),
                Vec2::new(283.0, 309.0),
                Vec2::new(283.0, 377.0),
                Vec2::new(166.0, 377.0),
            ],
            depth: 0.0,
            clip: None,
            opacity: 1.0,
            interactive: true,
            state: StateBits(0),
            face: None,
            count: 0,
            annotations: [NameRef::default(); 2],
        },
    );
    let plane = ScreenPlane::new(Affine3A::IDENTITY, window, 1.0, 1.0);
    layer.write(&mut builder, &plane, true);
    builder.finish();

    assert!(
        !frame.resolved[0].interactive,
        "cards written before an unanchored modal child stop being interactive"
    );
    let other = (frame.resolved.iter())
        .find(|element| frame.name(element.name) == "other")
        .expect("sibling control outside the modal is written");
    assert!(
        !other.interactive,
        "controls outside the modal child stop being interactive"
    );
    let close = (frame.resolved.iter())
        .find(|element| frame.name(element.name) == "close")
        .expect("control inside the modal child is written");
    assert!(
        close.interactive,
        "controls inside the modal child stay interactive"
    );
}
