//! The table on the phone layout (docs/vellum-3d.md, "Space and camera" and "Sizes"): the
//! camera fitted to the battlefield between the strips and the hand, the bands each part of the
//! table stands in, and the reachability of visible cards and piles.

use game_play::play::Show;
use game_table::profiles::{Band, Profile};
use game_table::table::Place;
use game_table::table::{Scroller, Table, Window};
use glam::Vec2;
use kit_frame::frame::{Frame, Resolved, Role};
use kit_probe::agent::Context;
use kit_probe::agent::checks::{on_screen, reachable};
use kit_ui::input::{Insets, Size};
use vellum_protocol::protocol::{CardType, RowName, Side, ZoneName};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder};

use crate::common::{before, draw, empty_frame, frame};

/// The compact windows used by the interface checks.
pub(crate) fn compact_sizes() -> Vec<(f32, f32)> {
    let data = crate::test_data::data();
    let profile = data.profiles.for_size(Size {
        width: 393.0,
        height: 759.0,
    });
    profile
        .test_windows()
        .map(|window| (window.size.width, window.size.height))
        .collect()
}

const MS: u64 = 1_000_000;

pub(crate) fn compact_window(width: f32, height: f32) -> Window {
    let size = Size { width, height };
    let data = crate::test_data::data();
    Window {
        size_class: None,
        size,
        scale: 3.0,
        safe_area: data.profiles.for_size(size).test_safe_area(),
    }
}

/// A phone window whose safe area is a different distance in from every edge.
pub(crate) fn uneven(width: f32, height: f32) -> Window {
    Window {
        safe_area: Insets {
            top: 47.0,
            right: 20.0,
            bottom: 21.0,
            left: 12.0,
        },
        ..compact_window(width, height)
    }
}

/// The table, alone, that a show draws for `view` at rest in `window`: no flat layer, whose
/// controls the game screen lays out.
pub(crate) fn frame_in(window: Window, view: &ViewBuilder) -> Frame {
    let mut view = view.clone();
    view.script(ScriptBuilder::reset().build());
    let mut show = Show::new(Table::new(crate::test_data::data(), window));
    show.push(Box::new(view.update()), Vec::new());
    frame(&mut show, &mut Frame::with_capacity(4096, 4096, 65_536), 0)
}

fn context(window: Window) -> Context {
    let data = crate::test_data::data();
    let profile = Profile::for_window(&data.profiles, window);
    Context {
        size_class: profile.size_class(),
        audit: data.audit,
        checks: profile.data().checks,
        size: window.size,
        safe_area: window.safe_area,
        at: 0,
    }
}

/// The faults `check` finds on cards.
pub(crate) fn card_faults(
    frame: &Frame,
    window: Window,
    check: fn(&Frame, &Context) -> Vec<kit_probe::agent::Fault>,
) -> Vec<String> {
    check(frame, &context(window))
        .into_iter()
        .map(|fault| fault.message)
        .filter(|message| message.starts_with("card "))
        .collect()
}

/// The box around an element's corners: left, top, right, bottom.
pub(crate) fn bounds(element: &Resolved) -> [f32; 4] {
    let xs = element.corners.map(|c| c.x);
    let ys = element.corners.map(|c| c.y);
    [
        xs.into_iter().fold(f32::INFINITY, f32::min),
        ys.into_iter().fold(f32::INFINITY, f32::min),
        xs.into_iter().fold(f32::NEG_INFINITY, f32::max),
        ys.into_iter().fold(f32::NEG_INFINITY, f32::max),
    ]
}

pub(crate) fn centre(element: &Resolved) -> Vec2 {
    element.corners.iter().copied().sum::<Vec2>() / 4.0
}

pub(crate) fn cards_at(frame: &Frame, place: Place) -> Vec<&Resolved> {
    (frame.resolved.iter())
        .filter(|element| element.role == Role::Card && element.place == place.into())
        .filter(|element| element.opacity > 0.0)
        .collect()
}

fn battlefield_place(side: Side, row: RowName) -> Place {
    Place::Card {
        zone: ZoneName::Battlefield,
        side,
        row: Some(row),
    }
}

#[test]
fn the_required_rectangle_lies_inside_the_battlefield_at_every_compact_size() {
    for (width, height) in compact_sizes() {
        for window in [compact_window(width, height), uneven(width, height)] {
            let compact_layout = layout(window);
            let camera = compact_layout.fit(window);
            let field = camera.area;
            assert!(camera.required_fits(), "{window:?}");
            for corner in camera.required_corners() {
                assert!(
                    corner.x >= field.x - 0.01
                        && corner.x <= field.x + field.width + 0.01
                        && corner.y >= field.y - 0.01
                        && corner.y <= field.y + field.height + 0.01,
                    "{window:?}: {corner} lies outside {field:?}"
                );
            }
            let inset = window.safe_area;
            assert!(field.x >= inset.left && field.y >= inset.top);
            assert!(field.x + field.width <= width - inset.right);
            assert!(field.y + field.height <= height - inset.bottom);
        }
    }
}

#[test]
fn the_camera_uses_the_battlefield_between_the_player_strips() {
    for (width, height) in compact_sizes() {
        let window = compact_window(width, height);
        let bands = compact_bands(window).expect("a phone window");
        let camera = layout(window).fit(window);
        assert!(
            (camera.area.y - bands.opponent_strip.bottom()).abs() < 0.01,
            "{window:?}: the battlefield begins below the opponent's strip"
        );
        assert!(
            (camera.area.y + camera.area.height - bands.your_strip.top).abs() < 0.01,
            "{window:?}: the battlefield ends above the viewer's strip"
        );
        assert!(camera.required_fits(), "{window:?}");
    }
}

#[test]
fn the_bands_follow_one_another_without_overlapping() {
    for (width, height) in compact_sizes() {
        for window in [compact_window(width, height), uneven(width, height)] {
            let bands = compact_bands(window).expect("a phone window");
            let order: [Band; 8] = [
                bands.opponent_strip,
                bands.opponent_back,
                bands.opponent_creatures,
                bands.middle,
                bands.your_creatures,
                bands.your_back,
                bands.your_strip,
                bands.hand,
            ];
            assert!((order[0].top - window.safe_area.top).abs() < 0.01);
            assert!((order[7].bottom() - height).abs() < 0.01);
            for pair in order.windows(2) {
                assert!(
                    (pair[0].bottom() - pair[1].top).abs() < 0.01,
                    "{window:?}: {pair:?}"
                );
            }
            for band in order {
                assert!(band.height > 0.0, "{window:?}: {band:?}");
            }
            let middle = layout(window)
                .centred_stack_line()
                .expect("the phone stack");
            assert!((middle - bands.middle.middle()).abs() < 0.01, "{window:?}");
        }
    }
    assert_eq!(compact_bands(Window::default()), None);
}

/// A table with both sides' rows, every card tapped, so that each row takes its tapped
/// footprint.
fn tapped_board() -> ViewBuilder {
    let mut view = ViewBuilder::new();
    for side in [Side::YOU, Side::OPPONENT] {
        for (name, types) in [
            ("Plains", vec![CardType::Land]),
            ("Island", vec![CardType::Land]),
            ("Serra Angel", vec![CardType::Creature]),
            ("Wall of Omens", vec![CardType::Creature]),
            ("Portable Hole", vec![CardType::Artifact]),
        ] {
            let card = view.card(ZoneName::Battlefield, side, name);
            card.types = types;
            card.tapped = true;
        }
    }
    view
}

#[test]
fn each_row_stands_in_its_band_and_no_row_covers_another() {
    for (width, height) in compact_sizes() {
        let window = compact_window(width, height);
        let bands = compact_bands(window).expect("a phone window");
        let frame = frame_in(window, &tapped_board());
        let rows = [
            (Side::OPPONENT, RowName::Lands, bands.opponent_back),
            (Side::OPPONENT, RowName::Others, bands.opponent_back),
            (Side::OPPONENT, RowName::Creatures, bands.opponent_creatures),
            (Side::YOU, RowName::Creatures, bands.your_creatures),
            (Side::YOU, RowName::Others, bands.your_back),
            (Side::YOU, RowName::Lands, bands.your_back),
        ];
        let mut boxes = Vec::new();
        for (side, row, band) in rows {
            let cards = cards_at(&frame, battlefield_place(side, row));
            assert!(!cards.is_empty(), "{width}x{height} {side:?} {row:?}");
            for card in cards {
                let [_, top, _, bottom] = bounds(card);
                assert!(
                    top >= band.top - 0.5 && bottom <= band.bottom() + 0.5,
                    "{width}x{height} {side:?} {row:?}: {top}..{bottom} leaves {band:?}"
                );
                boxes.push(((side, row), bounds(card)));
            }
        }
        for (i, (a_row, a)) in boxes.iter().enumerate() {
            for (b_row, b) in &boxes[i + 1..] {
                let apart = a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1];
                assert!(
                    apart || a_row == b_row,
                    "{width}x{height}: {a_row:?} {a:?} overlaps {b_row:?} {b:?}"
                );
            }
        }
        assert_eq!(card_faults(&frame, window, reachable), Vec::<String>::new());
        assert_eq!(card_faults(&frame, window, on_screen), Vec::<String>::new());
    }
}

#[test]
fn crowded_rows_keep_lands_visible_and_shrink_or_pile_other_permanents() {
    let mut view = ViewBuilder::new();
    for index in 0..14 {
        view.card(ZoneName::Battlefield, Side::YOU, &format!("Land {index}"))
            .types = vec![CardType::Land];
        view.card(ZoneName::Battlefield, Side::YOU, &format!("Bear {index}"))
            .types = vec![CardType::Creature];
        view.card(
            ZoneName::Battlefield,
            Side::OPPONENT,
            &format!("Rock {index}"),
        )
        .types = vec![CardType::Artifact];
    }
    for (width, height) in compact_sizes() {
        let window = compact_window(width, height);
        let frame = frame_in(window, &view);
        let table = Table::new(crate::test_data::data(), window);
        let placement = table.placement(&view.build(), &[]);
        for (side, row) in [
            (Side::YOU, RowName::Lands),
            (Side::YOU, RowName::Creatures),
            (Side::OPPONENT, RowName::Others),
        ] {
            let shown = cards_at(&frame, battlefield_place(side, row));
            let label = format!("{width}x{height} {side:?} {row:?}");
            if row == RowName::Lands {
                assert_eq!(shown.len(), 14, "{label}: small lands fit in their row");
            } else if let Some(top) = placement.rows.collapsed(side, row) {
                assert_eq!(shown.len(), 1, "{label}: the crowded row is one pile");
                assert_eq!(shown[0].id.0, u32::from(top.0), "{label}");
                assert_eq!(shown[0].count, 1, "{label}: the pile has no count badge");
                assert!(shown[0].interactive, "{label}: the pile can be opened");
            } else {
                let row = placement.rows.get(Scroller::Row(side, row));
                assert!(
                    row.scrolls(),
                    "{label}: cards beyond the visible row scroll"
                );
                assert_eq!(shown.len(), row.shown(), "{label}");
                assert_eq!(row.before() + shown.len() + row.after(), 14, "{label}");
            }
        }
        assert_eq!(card_faults(&frame, window, reachable), Vec::<String>::new());
        assert_eq!(card_faults(&frame, window, on_screen), Vec::<String>::new());
    }
}

#[test]
fn the_hand_runs_off_the_bottom_with_every_top_edge_in_reach() {
    for count in [1, 5, 7, 9, 14] {
        let mut view = ViewBuilder::new();
        for index in 0..count {
            view.card(ZoneName::Hand, Side::YOU, &format!("Card {index}"));
        }
        for (width, height) in compact_sizes() {
            let window = compact_window(width, height);
            let bands = compact_bands(window).expect("a phone window");
            let frame = frame_in(window, &view);
            let hand = Place::Card {
                zone: ZoneName::Hand,
                side: Side::YOU,
                row: None,
            };
            let cards = cards_at(&frame, hand);
            let label = format!("{count} cards at {width}x{height}");
            // The fan scrolls horizontally once the hand exceeds the rows that fit.
            // The app's scroll test follows that fan to its last card.
            assert!(!cards.is_empty(), "{label}: no visible cards");
            if count == 1 {
                assert_eq!(cards.len(), count, "{label}");
            }
            // The front row runs off the window's bottom, and every card's top stays clear of
            // the top safe inset.
            assert!(
                cards.iter().any(|card| bounds(card)[3] > height),
                "{label}: the hand is partly offscreen"
            );
            for card in &cards {
                let [left, top, right, _] = bounds(card);
                assert!(top >= window.safe_area.top, "{label}: {top}");
                assert!(
                    left >= -1.0 && right <= width + 1.0,
                    "{label}: {left}..{right}"
                );
            }
            if count <= 5 {
                for card in &cards {
                    assert!(
                        bounds(card)[1] >= bands.hand.top,
                        "{label}: one row stands in the hand band"
                    );
                }
            }
            assert_eq!(
                card_faults(&frame, window, reachable),
                Vec::<String>::new(),
                "{label}"
            );
        }
    }
}

/// A hand of several rows rises toward the table, and stops where the viewer's lands and other
/// permanents, tapped, still keep a square to press above it: the cards past what fits under
/// that height scroll instead of covering the back row, and then the creatures.
#[test]
fn a_hand_of_several_rows_leaves_every_back_row_card_reachable() {
    for count in [9, 14, 30] {
        let mut view = ViewBuilder::new();
        for index in 0..count {
            view.card(ZoneName::Hand, Side::YOU, &format!("Card {index}"));
        }
        for index in 0..4 {
            for (name, types) in [
                (format!("Land {index}"), vec![CardType::Land]),
                (format!("Relic {index}"), vec![CardType::Artifact]),
                (format!("Bear {index}"), vec![CardType::Creature]),
            ] {
                let card = view.card(ZoneName::Battlefield, Side::YOU, &name);
                card.types = types;
                card.tapped = index % 2 == 0;
            }
        }
        for (width, height) in compact_sizes() {
            let window = compact_window(width, height);
            let frame = frame_in(window, &view);
            assert_eq!(
                card_faults(&frame, window, reachable),
                Vec::<String>::new(),
                "{count} cards at {width}x{height}"
            );
        }
    }
}

/// The same viewport keeps the total above the resting hand as the fan gains rows.
#[test]
fn the_viewers_life_total_stays_in_place_when_the_hand_gains_rows() {
    for (width, height) in compact_sizes() {
        let window = compact_window(width, height);
        let mut show = Show::new(Table::new(crate::test_data::data(), window));
        let mut output = Frame::with_capacity(4096, 4096, 65_536);
        let initial = show.table().life_centre(Side::YOU);
        for count in [1, 5, 9, 14] {
            let mut view = ViewBuilder::new();
            for index in 0..count {
                view.card(ZoneName::Hand, Side::YOU, &format!("Card {index}"));
            }
            view.script(ScriptBuilder::reset().build());
            show.push(Box::new(view.update()), Vec::new());
            let frame = frame(&mut show, &mut output, 0);
            let hand = Place::Card {
                zone: ZoneName::Hand,
                side: Side::YOU,
                row: None,
            };
            let hand_top = (cards_at(&frame, hand).iter())
                .map(|card| bounds(card)[1])
                .fold(f32::INFINITY, f32::min);
            let table = show.table();
            let life = table.life_centre(Side::YOU);
            assert_eq!(life, initial, "{count} cards at {width}x{height}");
            assert!(life.y < hand_top, "the life orb stands above the hand");
            let target = table
                .camera()
                .to_screen(table.player_pose(Side::YOU).position);
            assert!(target.distance(life) < 0.5, "effects use the life anchor");
        }
    }
}

#[test]
fn the_stack_stands_in_the_middle_band_with_the_top_item_right_and_in_front() {
    for count in [1, 2, 4, 7, 20] {
        let mut view = ViewBuilder::new();
        for index in 0..count {
            view.card(ZoneName::Stack, Side::YOU, &format!("Spell {index}"));
        }
        view.card(ZoneName::Battlefield, Side::YOU, "Bear").types = vec![CardType::Creature];
        for (width, height) in compact_sizes() {
            let window = compact_window(width, height);
            let bands = compact_bands(window).expect("a phone window");
            let frame = frame_in(window, &view);
            let stack = Place::Card {
                zone: ZoneName::Stack,
                side: Side::YOU,
                row: None,
            };
            let items = cards_at(&frame, stack);
            let label = format!("a stack of {count} at {width}x{height}");
            assert!(!items.is_empty(), "{label}: the stack is visible");
            let top = format!("Spell {}", count - 1);
            let top = items
                .iter()
                .find(|item| frame.name(item.name) == top)
                .expect("the top spell is visible");
            for item in &items {
                let y = centre(item).y;
                assert!(
                    y >= bands.middle.top && y <= bands.middle.bottom(),
                    "{label}: {y} is off the middle band {:?}",
                    bands.middle
                );
                assert!(
                    centre(item).x <= centre(top).x && item.depth >= top.depth,
                    "{label}: the top spell sits at the right and in front"
                );
            }
            assert_eq!(
                card_faults(&frame, window, reachable)
                    .into_iter()
                    .filter(|message| message.starts_with("card \"Spell"))
                    .collect::<Vec<_>>(),
                Vec::<String>::new(),
                "{label}"
            );
            assert_eq!(
                card_faults(&frame, window, on_screen),
                Vec::<String>::new(),
                "{label}"
            );
        }
    }
}

#[test]
fn a_stack_item_leaves_every_tapped_creature_under_it_reachable() {
    let mut view = ViewBuilder::new();
    view.card(ZoneName::Stack, Side::YOU, "Spell");
    for side in [Side::YOU, Side::OPPONENT] {
        for index in 0..4 {
            let card = view.card(ZoneName::Battlefield, side, &format!("Bear {index}"));
            card.types = vec![CardType::Creature];
            card.tapped = true;
        }
    }
    let stack = Place::Card {
        zone: ZoneName::Stack,
        side: Side::YOU,
        row: None,
    };
    for (width, height) in compact_sizes() {
        let window = compact_window(width, height);
        let frame = frame_in(window, &view);
        let item = bounds(cards_at(&frame, stack)[0]);
        for side in [Side::YOU, Side::OPPONENT] {
            let row = cards_at(&frame, battlefield_place(side, RowName::Creatures));
            assert!(
                !row.is_empty() && row.iter().all(|card| card.interactive),
                "{width}x{height} {side:?}: the row has reachable cards or a pile"
            );
        }
        let target = context(window).checks.target_points;
        assert!(item[3] - item[1] >= target, "{width}x{height}: {item:?}");
        assert_eq!(
            card_faults(&frame, window, reachable),
            Vec::<String>::new(),
            "{width}x{height}"
        );
    }
}

#[test]
fn each_pile_lies_in_its_players_strip() {
    let view = ViewBuilder::sample();
    for (width, height) in compact_sizes() {
        let window = compact_window(width, height);
        let bands = compact_bands(window).expect("a phone window");
        let frame = frame_in(window, &view);
        let piles: Vec<&Resolved> = (frame.resolved.iter())
            .filter(|element| element.role == Role::Pile)
            .collect();
        assert!(!piles.is_empty());
        for pile in piles {
            let Some(Place::Card { side, .. }) = Place::in_frame(pile.place) else {
                panic!("a pile has a side");
            };
            let strip = match side {
                Side::YOU => bands.your_strip,
                Side::OPPONENT => bands.opponent_strip,
                _ => unreachable!("two seats"),
            };
            let [left, top, right, bottom] = bounds(pile);
            let middle = f32::midpoint(top, bottom);
            assert!(
                middle >= strip.top && middle <= strip.bottom() + 8.0,
                "{width}x{height} {side:?}: {middle} is off {strip:?}"
            );
            assert!(top >= window.safe_area.top, "{width}x{height}: {top}");
            assert!(left >= bands.left - 3.0 && right < width / 2.0);
        }
    }
}

/// A resize during a draw preserves the card's pose under the resized camera. The card then
/// lands in its new hand layout.
#[test]
fn resizing_mid_flight_into_and_between_compact_windows_keeps_the_pose() {
    for (from, to, banded) in [
        (Window::default(), compact_window(393.0, 759.0), true),
        (
            compact_window(393.0, 759.0),
            compact_window(430.0, 932.0),
            true,
        ),
        (compact_window(375.0, 647.0), Window::default(), false),
    ] {
        let (start, cards) = before();
        let (drawn, timings) = draw(&start, cards);
        let mut show = Show::new(Table::new(crate::test_data::data(), from));
        show.push(Box::new(start), Vec::new());
        show.push(Box::new(drawn.clone()), timings);
        let mut scratch = empty_frame();
        frame(&mut show, &mut scratch, 0);
        let card = usize::from(cards.top.0);
        frame(&mut show, &mut scratch, 150 * MS);
        let was = show.pose(card, 150 * MS).expect("the card is drawn");
        show.resize(to);
        let resized = frame(&mut show, &mut scratch, 150 * MS);
        let flying = resized
            .resolved
            .iter()
            .find(|item| item.role == Role::Card && item.id.0 == u32::from(cards.top.0))
            .expect("the resized frame draws the card");
        let (expected, _) = show.table().camera().card_box(&was);
        assert_eq!(
            flying.corners, expected,
            "{from:?} to {to:?}: the resized camera still draws the same pose"
        );
        assert_eq!(flying.pose, Some(was), "{from:?} to {to:?}");
        assert_eq!(show.table().layout().bands.is_some(), banded);
        frame(&mut show, &mut scratch, 400 * MS);
        // The view the show ends on lists the drawn card last in the hand, as it rests.
        let shown = &show.shown().expect("the draw is shown").view;
        let rest = show
            .table()
            .placement(shown, &[])
            .get(cards.top)
            .expect("the drawn card rests in the hand")
            .pose;
        let end = show.pose(card, 400 * MS).expect("the card is drawn");
        assert!(
            end.position.distance(rest.position) < 1e-3,
            "{from:?} to {to:?}: the card ends at its place in the new layout"
        );
    }
}

#[test]
fn a_regular_window_uses_its_profile_geometry() {
    let table = Table::new(crate::test_data::data(), Window::default());
    let anchored = layout(Window::default());
    assert_eq!(*table.layout(), anchored);
    let reference = table.profile().reference_layout().unwrap();
    assert_eq!(anchored.camera, reference.camera);
    assert_eq!(anchored.camera, table.profile().data().table.camera);
    assert_eq!(anchored.shape, reference.shape);
    assert!(anchored.hand().clear_right.is_some());
    assert!(anchored.hand().slide_below.is_some());
    assert!(layout(compact_window(393.0, 759.0)).bands.is_some());
}

/// A crowded row whose first permanent has an Aura peeking out to its right still leaves every
/// card after it a square to press. The row used to count that peek only where its permanent
/// was the last in view, so on the phone layout a crewed Vehicle with its Aura beside three
/// tapped creatures left the creatures 47 points apart, and each tapped card covered its
/// neighbour.
#[test]
fn an_aura_peeking_out_early_in_a_crowded_row_leaves_every_card_reachable() {
    let mut view = ViewBuilder::new();
    let vehicle = {
        let card = view.card(ZoneName::Battlefield, Side::YOU, "Vehicle");
        card.types = vec![CardType::Artifact, CardType::Creature];
        card.slot
    };
    let aura = view.card(ZoneName::Battlefield, Side::YOU, "Aura");
    aura.types = vec![CardType::Enchantment];
    aura.attached_to = Some(vehicle);
    for index in 0..3 {
        let card = view.card(ZoneName::Battlefield, Side::YOU, &format!("Bear {index}"));
        card.types = vec![CardType::Creature];
        card.tapped = true;
    }
    for (width, height) in compact_sizes() {
        let window = compact_window(width, height);
        let frame = frame_in(window, &view);
        assert_eq!(
            card_faults(&frame, window, reachable),
            Vec::<String>::new(),
            "{width}x{height}"
        );
    }
}

/// An Aura attached to a tapped creature peeks out past the creature's left edge far enough to
/// press, in a row with room to spare. The untapped Aura is narrower than the tapped creature,
/// so at the plain peek step it showed only 37 points past the creature's edge on the phone.
#[test]
fn an_aura_on_a_tapped_creature_peeks_out_far_enough_to_press() {
    let mut view = ViewBuilder::new();
    let creature = {
        let card = view.card(ZoneName::Battlefield, Side::YOU, "Spirit");
        card.types = vec![CardType::Creature];
        card.tapped = true;
        card.slot
    };
    let aura = view.card(ZoneName::Battlefield, Side::YOU, "Aura");
    aura.types = vec![CardType::Enchantment];
    aura.attached_to = Some(creature);
    view.card(ZoneName::Battlefield, Side::YOU, "Bear").types = vec![CardType::Creature];
    for (width, height) in compact_sizes() {
        let window = compact_window(width, height);
        let frame = frame_in(window, &view);
        assert_eq!(
            card_faults(&frame, window, reachable),
            Vec::<String>::new(),
            "{width}x{height}"
        );
    }
}

/// When an Aura and its host join a crowded row's pile, the pile is still reachable.
#[test]
fn a_crowded_row_with_an_attached_aura_keeps_its_pile_reachable() {
    let mut view = ViewBuilder::new();
    let host = {
        let card = view.card(ZoneName::Battlefield, Side::YOU, "Host");
        card.types = vec![CardType::Creature];
        card.slot
    };
    for index in 0..5 {
        view.card(ZoneName::Battlefield, Side::YOU, &format!("Bear {index}"))
            .types = vec![CardType::Creature];
    }
    let aura = view.card(ZoneName::Battlefield, Side::YOU, "Aura");
    aura.types = vec![CardType::Enchantment];
    aura.attached_to = Some(host);
    for (width, height) in compact_sizes() {
        let window = compact_window(width, height);
        let frame = frame_in(window, &view);
        let row = cards_at(&frame, battlefield_place(Side::YOU, RowName::Creatures));
        if let [pile] = row.as_slice() {
            assert_eq!(
                pile.count, 1,
                "{width}x{height}: the pile has no count badge"
            );
            assert!(pile.interactive, "{width}x{height}: the pile can be opened");
        } else {
            assert!(
                row.iter().any(|card| card.id.0 == u32::from(host.0)),
                "{width}x{height}: the Aura's host is visible"
            );
        }
        assert_eq!(
            card_faults(&frame, window, reachable),
            Vec::<String>::new(),
            "{width}x{height}"
        );
    }
}

pub(crate) fn compact_bands(window: Window) -> Option<game_table::profiles::TableBands> {
    Profile::for_window(&crate::test_data::data().profiles, window).bands()
}

fn layout(window: Window) -> game_table::table::Layout {
    Profile::for_window(&crate::test_data::data().profiles, window).layout()
}
