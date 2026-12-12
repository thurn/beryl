//! A looking frame knows which element each of its records belongs to (`Frame::owners`), in
//! drawing order, and `Frame::keep_only` draws a subtree alone: which lets `just client png --only`
//! show an element without the rest of the frame.

use glam::{Affine3A, Mat4, Vec2, Vec3};
use kit_base::atlas::Tier;
use kit_frame::frame::{
    Band, Draw, ElementId, Frame, FrameBuilder, NameRef, Place, Resolved, Role, Sprite, StateBits,
};

/// A flat-layer element whose parent is `parent`, at no particular place.
fn element(id: u32, parent: u32) -> Resolved {
    Resolved {
        id: ElementId(id),
        parent,
        role: Role::Region,
        name: NameRef::default(),
        place: Place::Layer,
        pose: None,
        corners: [Vec2::ZERO; 4],
        depth: 0.0,
        opacity: 1.0,
        clip: None,
        interactive: false,
        state: StateBits::default(),
        face: None,
        count: 1,
        annotations: Default::default(),
    }
}

#[test]
#[should_panic(expected = "a scene parent must be registered before its child")]
fn a_frame_cannot_register_a_child_before_its_parent() {
    let mut frame = Frame::with_capacity(2, 0, 16);
    let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, crate::card());
    builder.resolved("child", element(1, 1));
}

#[test]
#[should_panic(expected = "has multiple Show hosts")]
fn a_frame_cannot_register_two_hosts_for_one_object() {
    let mut frame = Frame::with_capacity(2, 0, 16);
    let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, crate::card());
    let first = builder.resolved("first", element(1, u32::MAX));
    builder.shows(first, ElementId(12));
    let second = builder.resolved("second", element(2, u32::MAX));
    builder.shows(second, ElementId(12));
}

/// A record whose red channel names it, so a test can read back which records remain.
fn quad(tag: u8) -> Draw {
    Draw::glyph(Affine3A::IDENTITY, [tag, 0, 0, 255], Sprite::default())
}

fn tags(frame: &Frame) -> Vec<u8> {
    frame.draws.iter().map(|draw| draw.tint[0]).collect()
}

/// A frame of a panel (element 0) holding a label (element 1), a sibling panel (element 2) and
/// the table's cloth, which belongs to no element. Records are pushed out of drawing order: the
/// sibling's record goes to an earlier band than the panel's.
fn built(frame: &mut Frame) {
    frame.looking = true;
    let mut builder = FrameBuilder::new(frame, Tier::Baseline, crate::card());
    builder.camera(Mat4::IDENTITY);
    builder.draw(
        Band::Opaque,
        Draw::table(Affine3A::from_translation(Vec3::Z * 0.9), [9, 0, 0, 255]),
    );
    let panel = builder.resolved("panel", element(1, u32::MAX));
    builder.draw(Band::LayerCover, quad(10));
    let _label = builder.resolved("label", element(2, panel));
    builder.draw(Band::LayerCover, quad(11));
    builder.draw(Band::LayerCover, quad(12));
    let _sibling = builder.resolved("sibling", element(3, u32::MAX));
    builder.draw(Band::Layer, quad(20));
    builder.finish();
}

#[test]
fn each_record_names_its_element_in_drawing_order() {
    let mut frame = Frame::with_capacity(8, 8, 64);
    built(&mut frame);
    assert_eq!(tags(&frame), vec![9, 20, 10, 11, 12]);
    assert_eq!(frame.owners, vec![u32::MAX, 2, 0, 1, 1]);
}

#[test]
fn a_frame_not_looking_records_no_owners() {
    let mut frame = Frame::with_capacity(8, 8, 64);
    built(&mut frame);
    frame.looking = false;
    let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, crate::card());
    builder.resolved("panel", element(1, u32::MAX));
    builder.draw(Band::Layer, quad(10));
    builder.finish();
    assert!(frame.owners.is_empty());
}

#[test]
fn keeping_a_subtree_drops_everything_else_and_its_bands_follow() {
    let mut frame = Frame::with_capacity(8, 8, 64);
    built(&mut frame);
    frame.keep_only(|owner| owner <= 1);
    assert_eq!(tags(&frame), vec![10, 11, 12], "the panel and its label");
    assert_eq!(frame.owners, vec![0, 1, 1]);
    assert_eq!(frame.opaque, 0, "the cloth belongs to no element");
    assert_eq!(frame.band(0), Some(Band::LayerCover));
    let cover = Band::LayerCover as usize;
    assert_eq!(frame.bands[cover]..frame.bands[cover + 1], 0..3);
    assert_eq!(frame.layer, 0);
}

#[test]
fn popup_paint_covers_earlier_labels_and_filtering_keeps_the_draw_ranges_valid() {
    use kit_base::geometry::Rect;
    use kit_base::paint::MenuSurface;
    use kit_frame::frame::MenuPaint;

    let mut frame = Frame::with_capacity(4, 12, 64);
    frame.looking = true;
    let mut builder = FrameBuilder::new(&mut frame, Tier::Enhanced, crate::card());
    let rect = Rect {
        x: 7.0,
        y: 3.0,
        width: 120.0,
        height: 44.0,
    };
    builder.with_layer_band(Band::Foreground, |builder| {
        builder.resolved("list", element(2, u32::MAX));
        builder.menu_face(MenuSurface::Popup, rect, 0.0, 1.0, false, |b| {
            b.draw(Band::Layer, quad(3));
        });
        builder.draw(Band::Layer, quad(4));
    });
    builder.resolved("row", element(1, u32::MAX));
    builder.menu_face(MenuSurface::Button, rect, 0.0, 1.0, false, |b| {
        b.draw(Band::Layer, quad(1));
    });
    builder.draw(Band::Layer, quad(2));
    builder.draw(Band::Opaque, quad(0));
    builder.finish();
    let [row, list] = frame.menu_faces.as_slice() else {
        panic!("missing faces")
    };
    assert!(list.elevation > row.elevation);
    assert_eq!(row.paint, 1..2);
    assert_eq!(list.paint, 3..4);
    assert_eq!(tags(&frame), [0, 1, 2, 3, 4]);
    assert_eq!(
        frame.menu_paint(frame.layer..5).collect::<Vec<_>>(),
        [
            MenuPaint::Face(row),
            MenuPaint::Records(2..3),
            MenuPaint::Face(list),
            MenuPaint::Records(4..5),
        ]
    );
    frame.keep_only(|owner| owner == 0);
    assert_eq!(tags(&frame), [3, 4]);
    assert_eq!(frame.menu_faces.len(), 1);
    assert_eq!(frame.menu_faces[0].paint, 0..1);
    let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, crate::card());
    builder.draw(Band::Opaque, quad(5));
    assert!(builder.finish().menu_faces.is_empty());
}

#[test]
fn adjacent_buttons_share_a_batch_but_a_covering_control_preserves_paint_order() {
    use kit_base::geometry::Rect;
    use kit_base::paint::MenuSurface;

    let mut frame = Frame::with_capacity(4, 16, 64);
    frame.looking = true;
    let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, crate::card());
    for (tag, x) in [(1_u8, 0.0), (3, 60.0), (5, 30.0)] {
        builder.resolved("button", element(u32::from(tag), u32::MAX));
        let rect = Rect {
            x,
            y: 0.0,
            width: 50.0,
            height: 44.0,
        };
        builder.menu_face(MenuSurface::Button, rect, 0.0, 1.0, false, |b| {
            b.draw(Band::Layer, quad(tag));
        });
        builder.draw(Band::Layer, quad(tag + 1));
    }
    builder.finish();
    assert_eq!(tags(&frame), [1, 3, 2, 4, 5, 6]);
    frame.keep_only(|owner| owner != 0);
    assert_eq!(tags(&frame), [3, 4, 5, 6]);
    assert_eq!(frame.menu_faces[0].paint, 0..1);
    assert_eq!(frame.menu_faces[1].paint, 2..3);
    frame.keep_records(|at| at >= 2);
    assert_eq!(tags(&frame), [5, 6]);
    assert_eq!(frame.menu_faces.len(), 1);
    assert_eq!(frame.menu_faces[0].paint, 0..1);
}
