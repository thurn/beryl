//! The shipped profiles select a layout and fit their named slots to the window.

#[path = "../../../../test_profiles.rs"]
mod test_profiles;

use test_profiles::SHIPPED;

use game_table::profiles::Profile;
use game_table::table::Window;
use kit_base::data::effect::SHIPPED as SHIPPED_EFFECTS;
use kit_base::data::profiles::Region;
use kit_base::geometry::{Rect, Size};
use kit_scene::{SizeClass, Slot};

use crate::reference;

#[test]
fn the_shorter_side_orientation_and_touch_select_the_profile() {
    use kit_base::data::profiles::Touch;

    let data = crate::test_data::data();
    let touch = data.profiles.clone().with_touch(Touch::Always);
    for (profiles, width, height, name, class) in [
        (&data.profiles, 499.9, 1200.0, "phone", SizeClass::Compact),
        (
            &data.profiles,
            1200.0,
            499.9,
            "landscape",
            SizeClass::Compact,
        ),
        (&data.profiles, 499.9, 499.9, "phone", SizeClass::Compact),
        (&data.profiles, 500.0, 500.0, "desktop", SizeClass::Regular),
        (&data.profiles, 1200.0, 500.0, "desktop", SizeClass::Regular),
        (&touch, 852.0, 393.0, "landscape", SizeClass::Compact),
        (&touch, 1180.0, 820.0, "desktop", SizeClass::Regular),
        (&touch, 820.0, 1180.0, "phone", SizeClass::Compact),
    ] {
        let window = Window {
            size: Size { width, height },
            scale: 2.0,
            ..Window::default()
        };
        let profile = Profile::for_window(profiles, window);
        assert_eq!(profile.data().name, name, "{width}x{height}");
        assert_eq!(profile.size_class(), class);
    }
    assert_eq!(
        data.profiles.for_size_class(SizeClass::Compact).name,
        "phone"
    );
    assert_eq!(
        data.profiles.for_size(Window::default().size).table.camera,
        reference().camera
    );
}

#[test]
fn every_named_slot_fits_in_each_test_window() {
    let data = crate::test_data::data();
    assert_eq!(data.profiles.iter().len(), 3);
    for definition in data.profiles.iter() {
        for window in definition.test_windows() {
            let profile = Profile::for_window(&data.profiles, window);
            assert_eq!(profile.data().name, definition.name);
            let safe = Slot::safe_area(window);
            for (&name, spec) in &definition.slots {
                let bounds = if spec.region == Region::Window {
                    Rect {
                        width: window.size.width,
                        height: window.size.height,
                        ..Rect::default()
                    }
                } else {
                    safe
                };
                let slot = profile.slot(name).expect("declared slot").rect;
                assert!(slot.width > 0.0 && slot.height > 0.0, "{name}: {slot:?}");
                assert!(slot.x >= bounds.x && slot.y >= bounds.y, "{name}: {slot:?}");
                assert!(
                    slot.x + slot.width <= bounds.x + bounds.width
                        && slot.y + slot.height <= bounds.y + bounds.height,
                    "{name}: {slot:?} outside {bounds:?}"
                );
            }
        }
    }
}

#[test]
fn the_windows_use_the_supplied_table_and_screen_tuning() {
    use std::sync::Arc;

    use game_table::table::Table;
    use kit_base::data::Data;
    use kit_base::data::profiles::HeldDraw;

    let renamed = SHIPPED[1]
        .1
        .replace("\"name\": \"phone\"", "\"name\": \"narrow test\"")
        .replace("\"side\": 8,", "\"side\": 14,")
        .replace("\"target_points\": 44,", "\"target_points\": 46,")
        .replace("\"size\": 1.57,", "\"size\": 1.65,")
        .replace("\"action_height\": 48,", "\"action_height\": 52,")
        .replacen(
            "\"inset\": [0, 16, 16, 16]",
            "\"inset\": [0, 22, 16, 22]",
            1,
        );
    let definitions: Vec<_> = SHIPPED_EFFECTS
        .iter()
        .map(|name| {
            beryl_test_files::read_to_string(format!("data/client/effects/{name}.json")).unwrap()
        })
        .collect();
    let effects = SHIPPED_EFFECTS
        .iter()
        .copied()
        .zip(definitions.iter().map(String::as_str));
    let data = Data::parse(
        |name| {
            beryl_test_files::read_to_string(format!("data/client/{name}"))
                .map_err(|error| format!("{name}: {error}"))
        },
        &[("narrow-test.json", &renamed), SHIPPED[2]],
        effects,
    )
    .unwrap();
    let narrow = data.profiles.iter().next().unwrap().usual_window();
    let mut table = Table::new(Arc::new(data), Window::default());

    table.resize(narrow, None);
    assert_eq!(table.profile().data().name, "narrow test");
    assert_eq!(table.layout().target.to_bits(), 46.0_f32.to_bits());
    assert_eq!(table.camera().area.x.to_bits(), 14.0_f32.to_bits());
    let HeldDraw::OverRest { size, .. } = table.layout().play.held_draw else {
        panic!("the draw must be held over the resting card");
    };
    assert_eq!(size.to_bits(), 1.65_f32.to_bits());
    let column = table.profile().screen_column().expect("scrolling column");
    assert_eq!(column.bounds.x.to_bits(), 22.0_f32.to_bits());
    assert_eq!(
        column.action(kit_ui::widgets::button("Keep")).style.height,
        Some(52.0)
    );
}

#[test]
fn the_reference_and_window_layouts_read_the_supplied_geometry() {
    use kit_base::data::profiles::Profiles;

    let shipped = Profiles::parse(&SHIPPED, crate::test_data::data().card).unwrap();
    let window = shipped.fallback().usual_window();
    let modified = SHIPPED[2]
        .1
        .replace("\"pitch_degrees\": 27.0", "\"pitch_degrees\": 29.0")
        .replace("\"depth\": 300", "\"depth\": 306");
    let profiles = Profiles::parse(
        &[SHIPPED[1], (SHIPPED[2].0, &modified)],
        crate::test_data::data().card,
    )
    .unwrap();
    let profile = Profile::for_window(&profiles, window);
    let reference = profile.reference_layout().unwrap();
    let layout = profile.layout();

    assert_eq!(reference.camera.pitch_degrees.to_bits(), 29.0_f32.to_bits());
    assert_eq!(reference.hand.depth.to_bits(), 306.0_f32.to_bits());
    assert_eq!(layout.camera.pitch_degrees.to_bits(), 29.0_f32.to_bits());
    assert_eq!(layout.hand.depth.to_bits(), 306.0_f32.to_bits());

    // The fitted hand clears the turn controls, which move with the window's right edge.
    let mut wider = window;
    wider.size.width += 100.0;
    let wider_layout = Profile::for_window(&profiles, wider).layout();
    let right = layout.hand.clear_right.expect("desktop hand clearance");
    let wider_right = wider_layout
        .hand
        .clear_right
        .expect("desktop hand clearance");
    assert_eq!((wider_right - right).to_bits(), 100.0_f32.to_bits());
}

#[test]
fn a_put_back_tray_uses_the_deck_geometry_of_its_own_profile() {
    use std::sync::Arc;

    use beryl_protocol::protocol::ObjectId;
    use game_table::table::{Held, Table, TrayKind};
    use kit_base::data::profiles::Profiles;

    let compact = SHIPPED[1]
        .1
        .replace("\"deck_backs\": 4", "\"deck_backs\": 5");
    let regular = SHIPPED[2]
        .1
        .replace("\"deck_backs\": 4", "\"deck_backs\": 3");
    let mut data = (*crate::test_data::data()).clone();
    data.profiles = Profiles::parse(
        &[(SHIPPED[1].0, &compact), (SHIPPED[2].0, &regular)],
        data.card,
    )
    .unwrap();
    let data = Arc::new(data);
    let held = Held {
        piles: vec![vec![], vec![ObjectId(1)]],
        rooms: vec![Some(1), Some(1)],
        kind: TrayKind::PutBack,
    };
    for (definition, count) in data.profiles.iter().zip([5, 3]) {
        let table = Table::new(Arc::clone(&data), definition.usual_window());
        assert_eq!(table.profile().tray(), table.layout().tray);
        assert_eq!(table.tray_poses(&held).library.len(), count);
    }
}

#[test]
fn a_tray_narrower_than_a_card_keeps_its_cards_and_drops_inside_the_band() {
    use std::sync::Arc;

    use beryl_protocol::protocol::ObjectId;
    use game_table::table::{Held, Table, TrayKind, landing, tray_area, tray_boxes};
    use glam::Vec2;
    use kit_base::data::profiles::Profiles;
    use kit_scene::hit::{contains, corner_bounds};

    let mut data = (*crate::test_data::data()).clone();
    let regular = SHIPPED[2]
        .1
        .replace("\"half_most\": 650", "\"half_most\": 40");
    data.profiles = Profiles::parse(&[SHIPPED[1], (SHIPPED[2].0, &regular)], data.card).unwrap();
    let table = Table::new(Arc::new(data), Window::default());
    let camera = table.camera();
    let size = camera.window.size;
    let space = table.layout().tray;
    let band = tray_area(space, size);
    assert!((band.width - 80.0 * size.height / space.stage_height).abs() < 0.01);
    for kind in [TrayKind::Boxes, TrayKind::PutBack] {
        let mut held = Held {
            piles: vec![vec![], vec![]],
            rooms: vec![Some(1), Some(1)],
            kind,
        };
        let empty = table.tray_poses(&held);
        assert!(empty.cards.is_empty());
        let areas = tray_boxes(&held, space, size);
        assert_eq!(areas.len(), 2);
        for (pile, area) in areas.iter().enumerate() {
            assert!(contains(band, *area), "{area:?} is inside {band:?}");
            let middle = Vec2::new(area.x + area.width / 2.0, area.y + area.height / 2.0);
            assert_eq!(
                landing(&held, space, size, middle, ObjectId(1)),
                Some((pile, 0))
            );
        }
        held.piles[1].push(ObjectId(1));
        let poses = table.tray_poses(&held);
        let rect = corner_bounds(camera.card_corners(poses.cards[0].1.transform()));
        assert!(rect.width > 0.0);
        assert!(contains(band, rect), "{rect:?} is inside {band:?}");
        assert!(contains(tray_boxes(&held, space, size)[1], rect));
        assert_eq!(
            landing(
                &held,
                space,
                size,
                Vec2::new(band.x - 1.0, rect.y),
                ObjectId(1)
            ),
            None
        );
    }

    let held = Held {
        piles: vec![vec![ObjectId(1)]],
        ..Held::default()
    };
    let poses = table.tray_poses(&held);
    let rect = corner_bounds(camera.card_corners(poses.cards[0].1.transform()));
    assert!(rect.width > 0.0 && rect.width <= band.width + 0.01);
    assert!(rect.x >= band.x - 0.01);
}
