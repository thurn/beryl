//! The focus targets of a flat screen: its controls in tree order, none for a covered control,
//! and only a sheet's controls while the sheet holds the focus.

use glam::Affine3A;
use kit_base::geometry::{Window, plane::ScreenPlane};
use kit_frame::frame::{Frame, FrameBuilder};
use kit_scene::hit::{hit, is_within};
use kit_scene::targets::{Group, Scope, Target, focus_targets, no_table};
use kit_ui::element::{Element, Position, column, row};
use kit_ui::input::Tier;
use kit_ui::layout::Layer;
use kit_ui::widgets::button;

/// The frame `layer` writes on its own in a 1440 by 900 point window.
fn write(layer: &mut Layer) -> Frame {
    let mut frame = Frame::with_capacity(64, 256, 4096);
    let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, crate::card());
    let (layout_nodes, text_runs) = layer.take_work();
    builder.layout_work(layout_nodes, text_runs);
    let plane = ScreenPlane::new(Affine3A::IDENTITY, Window::default(), 1.0, 1.0);
    layer.write(&mut builder, &plane, true);
    builder.finish();
    frame
}

fn pressable(name: &str) -> Element {
    button(name).name(name).on_press(name.to_owned())
}

/// The names of the targets, after checking that a press at each one's press point reaches it.
fn names(frame: &Frame, targets: &[Target]) -> Vec<String> {
    targets
        .iter()
        .map(|target| {
            let name = frame.name(frame.resolved[target.index as usize].name);
            let reached = hit(frame, target.press);
            assert!(
                reached.is_some_and(|at| is_within(frame, at, target.index)),
                "a press at the press point of {name} reaches {reached:?}"
            );
            name.to_owned()
        })
        .collect()
}

fn screen(sheet: Option<Element>) -> Element {
    column()
        .name("screen")
        .width(1440.0)
        .height(900.0)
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
fn flat_controls_are_listed_in_tree_order() {
    let mut layer = Layer::new();
    layer.show(Some(screen(None)));
    let frame = write(&mut layer);
    let scope = Scope::of(&layer, true);
    assert_eq!(scope, Scope::Screen);
    let targets = focus_targets(&frame, scope, &no_table);
    assert_eq!(names(&frame, &targets), ["one", "two", "three"]);
    assert!(targets.iter().all(|target| target.group == Group::Edge));
}

#[test]
fn a_covered_control_has_no_target() {
    let mut layer = Layer::new();
    let cover = row()
        .name("cover")
        .position(Position::Absolute)
        .inset([Some(0.0), Some(0.0), Some(0.0), Some(0.0)])
        .background([40, 40, 40, 255]);
    let screen = column()
        .name("screen")
        .width(1440.0)
        .height(900.0)
        .child(
            row()
                .name("covered")
                .child(pressable("hidden"))
                .child(cover),
        )
        .child(pressable("shown"));
    layer.show(Some(screen));
    let frame = write(&mut layer);
    let targets = focus_targets(&frame, Scope::of(&layer, true), &no_table);
    assert_eq!(names(&frame, &targets), ["shown"]);
}

#[test]
fn a_sheet_scope_lists_only_the_sheets_controls() {
    let mut layer = Layer::new();
    let sheet = column()
        .name("sheet")
        .holds_focus()
        .child(pressable("save"))
        .child(pressable("close"));
    layer.show(Some(screen(Some(sheet))));
    let frame = write(&mut layer);
    let scope = Scope::of(&layer, true);
    assert!(matches!(scope, Scope::Within(_)));
    let targets = focus_targets(&frame, scope, &no_table);
    assert_eq!(names(&frame, &targets), ["save", "close"]);
    assert!(targets.iter().all(|target| target.group == Group::Sheet));
    // The whole screen still lists every control.
    let all = focus_targets(&frame, Scope::Screen, &no_table);
    assert_eq!(
        names(&frame, &all),
        ["one", "two", "three", "save", "close"]
    );
}
