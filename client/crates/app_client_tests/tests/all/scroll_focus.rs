//! Keyboard and controller focus scrolls what it moves to into view: a move along a hand too
//! large for the window scrolls the hand so that every card can be focused in turn, focus put on
//! a catalog row scrolled out of its list scrolls the list, the scroll actions page the scroll
//! area that holds the focus, and a crowded battlefield row drawn as one pile never scrolls.

use app_client::driver::{Page, Recording};
use app_client::{Client, Config, Input};
use game_probe::story::{Body, Story};
use game_table::table::{Place, Scroller};
use glam::Vec2;
use kit_frame::frame::{Frame, Place as FramePlace, Role};
use kit_scene::hit::{bounds, hit};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Insets, Nav, PadEvent, Size, Tier};
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::protocol::{RowName, Side, ZoneName};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder};

use super::flat_layer::{fill_glyphs, find};

/// A small phone held upright, and a desktop window.
const WINDOWS: [Size; 2] = [
    Size {
        width: 375.0,
        height: 647.0,
    },
    Size {
        width: 1600.0,
        height: 900.0,
    },
];

const TICK: u64 = 8_333_333;

/// A table whose viewer holds `count` cards named "Card 0" onward.
fn hand(count: usize, size: Size) -> Page {
    let mut view = ViewBuilder::new();
    for index in 0..count {
        view.card(ZoneName::Hand, Side::You, &format!("Card {index}"));
    }
    view.script(ScriptBuilder::reset().build());
    let messages = vec![FixtureMessage::game_update(&view.update())];
    let mut page = Page::new(
        crate::test_data::data(),
        Recording(messages).into(),
        Side::You,
        size,
    )
    .expect("the page opens");
    page.still();
    page
}

/// The number of the hand card focus is on, if it is on one, after checking that a press at
/// its press point reaches it and, while the hand scrolls, that the point is inside the window.
fn focused_card(page: &mut Page) -> Option<usize> {
    let (focus, shown) = page.focus();
    let focus = focus.expect("something is focused");
    assert!(shown, "the focus highlight shows");
    let size = page.size();
    // A desktop hand of many cards closes up instead of scrolling, and dips below the window's
    // bottom edge, so the window holds only the press points of a hand that scrolls.
    let scrolls = page.table().row_window(Scroller::Hand).scrolls();
    let frame = page.frame();
    let (index, element) = (frame.resolved.iter().enumerate())
        .find(|(_, element)| element.id == focus.id && element.place == focus.place)
        .expect("the focused thing is drawn");
    let press = focus.press;
    assert!(
        !scrolls || (0.0..size.width).contains(&press.x) && (0.0..size.height).contains(&press.y),
        "the press point {press} is inside the {size:?} window"
    );
    if element.role != Role::Card {
        return None;
    }
    assert_eq!(
        hit(frame, press).map(|at| at as usize),
        Some(index),
        "a press at the press point reaches the focused card"
    );
    let name = frame.name(element.name);
    name.strip_prefix("Card ")?.parse().ok()
}

/// Moves the focus with `nav` when a hand card lies that way from the focused one, and returns
/// the number of the card it moved to if that is not in `seen`.
fn moved(page: &mut Page, nav: Nav, seen: &[usize]) -> Option<usize> {
    let (focus, _) = page.focus();
    let from = focus?.rect;
    let centre = |rect: kit_base::geometry::Rect| {
        Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
    };
    let at = centre(from);
    let beyond = (page.focus_targets().iter())
        .filter(|target| target.group == kit_scene::targets::Group::Table(1))
        .any(|target| {
            let to = centre(target.rect) - at;
            match nav {
                Nav::Right => to.x > 1.0 && to.y.abs() < from.height / 4.0,
                Nav::Left => to.x < -1.0 && to.y.abs() < from.height / 4.0,
                Nav::Down => to.y > from.height / 4.0,
                _ => to.y < -from.height / 4.0,
            }
        });
    if !beyond {
        return None;
    }
    page.nav(nav);
    page.still();
    focused_card(page).filter(|card| !seen.contains(card))
}

#[test]
fn every_card_of_a_scrolled_hand_can_be_focused_in_turn() {
    // Thirty cards scroll on the phone. A desktop hand never scrolls: it closes up to fit, so
    // it gets a hand of twenty, which the walk crosses the same way.
    for (size, count) in WINDOWS.into_iter().zip([30, 20]) {
        let mut page = hand(count, size);
        let scrolls = page.table().row_window(Scroller::Hand).scrolls();
        assert_eq!(
            scrolls,
            size.width < 600.0,
            "the hand scrolls only on the phone"
        );
        page.nav(Nav::Right);
        page.still();
        // To the left end, and then along to the right end.
        let mut at = focused_card(&mut page).expect("a move focuses a hand card");
        for _ in 0..count {
            if at == 0 {
                break;
            }
            page.nav(Nav::Left);
            page.still();
            at = focused_card(&mut page).expect("Left stays in the hand");
        }
        let mut walk = vec![at];
        while let Some(next) = moved(&mut page, Nav::Right, &walk) {
            walk.push(next);
        }
        assert_eq!(
            walk,
            (0..walk.len()).collect::<Vec<_>>(),
            "each move right focuses the next card in a {size:?} window"
        );
        // The phone's hand can end in two rows. The next row can be above or below
        // the end of the rightward walk, depending on how the hand clears the piles.
        if walk.len() < count {
            while let Some(next) = moved(&mut page, Nav::Up, &walk)
                .or_else(|| moved(&mut page, Nav::Down, &walk))
                .or_else(|| moved(&mut page, Nav::Left, &walk))
            {
                walk.push(next);
            }
        }
        walk.sort_unstable();
        walk.dedup();
        assert_eq!(
            walk,
            (0..count).collect::<Vec<_>>(),
            "every card is focused"
        );
        // Page Up and Page Down page the hand that holds the focus.
        if scrolls {
            let window = page.table().row_window(Scroller::Hand);
            let (nav, toward) = if window.after() > 0 {
                (
                    Nav::ScrollDown,
                    window.first() + window.shown().min(window.after()),
                )
            } else {
                (Nav::ScrollUp, window.first().saturating_sub(window.shown()))
            };
            page.nav(nav);
            page.still();
            assert_eq!(page.table().row_window(Scroller::Hand).first(), toward);
        }
    }
}

#[test]
fn a_mouse_users_arrows_still_scroll_the_row_they_pressed() {
    use kit_ui::input::{Button, KeyCode, Modifiers, Pointer, PointerKind, PointerPhase};

    let mut page = hand(60, WINDOWS[0]);
    let frame = page.frame();
    let card = (frame.resolved.iter())
        .find(|element| {
            element.role == Role::Card
                && element.opacity > 0.0
                && matches!(
                    Place::in_frame(element.place),
                    Some(Place::Card {
                        zone: ZoneName::Hand,
                        ..
                    })
                )
        })
        .expect("a hand card is drawn");
    let rect = bounds(card);
    let point = Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height * 0.8);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        page.give_input(Input::Device(DeviceInput::Pointer(Pointer {
            id: 0,
            kind: PointerKind::Mouse,
            phase,
            position: point,
            button: Button::Primary,
            wheel: Vec2::ZERO,
            modifiers: Modifiers::default(),
        })));
    }
    page.key(KeyCode::ArrowRight);
    page.still();
    assert_eq!(page.table().row_window(Scroller::Hand).first(), 1);
}

/// A captured catalog prompt at the story's window size.
fn captured(story: &str) -> Client {
    let story = Story::parse(story).expect("the capture parses");
    let Body::Capture { capture, .. } = story.body else {
        panic!("the story is a capture");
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

const CATALOGS: [&str; 2] = [
    include_str!("../../../game_table/stories/portrait-word-catalog-scroll.story"),
    include_str!("../../../game_table/stories/predict-catalog-scroll.story"),
];

/// The catalog list's rows drawn in `frame`, top first, each with its element index and
/// whether it lies wholly inside the list's box.
fn rows(frame: &Frame) -> Vec<(usize, bool)> {
    let list = find(frame, Role::List, "entries");
    let area = bounds(&frame.resolved[list]);
    let mut rows: Vec<(usize, bool, f32)> = (frame.resolved.iter().enumerate())
        .filter(|(_, element)| element.parent as usize == list && element.role == Role::Button)
        .map(|(index, element)| {
            let rect = bounds(element);
            let inside =
                rect.y >= area.y - 0.5 && rect.y + rect.height <= area.y + area.height + 0.5;
            (index, inside, rect.y)
        })
        .collect();
    rows.sort_by(|a, b| a.2.total_cmp(&b.2));
    rows.into_iter()
        .map(|(index, inside, _)| (index, inside))
        .collect()
}

#[test]
fn focus_on_a_catalog_row_out_of_view_scrolls_the_list_to_it() {
    for story in CATALOGS {
        let mut client = captured(story);
        let frame = client.frame(2 * TICK);
        let all = rows(frame);
        let (last, inside) = *all.last().expect("the catalog has rows");
        assert!(!inside, "the last row starts out of view");
        let id = frame.resolved[last].id;
        client.set_focus(id, FramePlace::Layer);
        client.show_focus();
        client.prepare(3 * TICK);
        let frame = client.frame(3 * TICK);
        let row = (rows(frame).into_iter()).find(|(index, _)| frame.resolved[*index].id == id);
        assert_eq!(
            row.map(|row| row.1),
            Some(true),
            "the focused row is in view"
        );
    }
}

#[test]
fn the_scroll_actions_page_the_list_that_holds_the_focus() {
    for story in CATALOGS {
        let mut client = captured(story);
        let frame = client.frame(2 * TICK);
        let list = find(frame, Role::List, "entries");
        let top = |frame: &Frame| bounds(&frame.resolved[rows(frame)[0].0]).y;
        let start = top(frame);
        let first = frame.resolved[rows(frame)[0].0].id;
        client.set_focus(first, FramePlace::Layer);
        client.show_focus();
        let scroll = |client: &mut Client, nav: Nav, now: u64| {
            for phase in [kit_ui::input::NavPhase::Down, kit_ui::input::NavPhase::Up] {
                client.handle(Input::Device(DeviceInput::Nav(kit_ui::input::NavEvent {
                    action: nav,
                    phase,
                })));
            }
            client.prepare(now);
            client.frame(now);
        };
        scroll(&mut client, Nav::ScrollDown, 3 * TICK);
        let paged = top(client.last_frame());
        assert!(
            paged < start - 1.0,
            "Page Down scrolls the list: {start} to {paged}"
        );
        scroll(&mut client, Nav::ScrollUp, 4 * TICK);
        assert!(
            (top(client.last_frame()) - start).abs() < 0.5,
            "Page Up scrolls it back"
        );
        // The right stick scrolls the same list by the points it gives.
        client.handle(Input::Device(DeviceInput::Pad(PadEvent::Scroll(40.0))));
        client.prepare(5 * TICK);
        let frame = client.frame(5 * TICK);
        let moved = start - top(frame);
        assert!(
            moved > 1.0 && moved < 40.5,
            "the stick scrolls at most 40 points, to the list's end: {moved}"
        );
        assert_eq!(find(frame, Role::List, "entries"), list);
    }
}

#[test]
fn focus_on_a_crowded_row_drawn_as_one_pile_does_not_scroll_it() {
    let mut client = super::collapsed_row::client(super::collapsed_row::paying_with_lands());
    client.frame(TICK);
    let lands = Scroller::Row(Side::You, RowName::Lands);
    let before = client.table().row_window(lands);
    let pile = (client.focus_targets().into_iter())
        .find(|target| {
            matches!(
                Place::in_frame(target.place),
                Some(Place::Card {
                    zone: ZoneName::Battlefield,
                    side: Side::You,
                    row: Some(RowName::Lands),
                })
            )
        })
        .expect("the land row is a target");
    client.set_focus(pile.id, pile.place);
    client.show_focus();
    client.prepare(2 * TICK);
    client.frame(2 * TICK);
    assert_eq!(client.table().row_window(lands), before);
    assert!(client.focus().is_some_and(|focus| focus.id == pile.id));
}
