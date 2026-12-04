//! Keyboard and controller focus scrolls what it moves to into view: a move along a hand too
//! large for the window scrolls the hand so that every card can be focused in turn, focus put on
//! a catalog row scrolled out of its list scrolls the list, the scroll actions page the scroll
//! area that holds the focus, and a crowded battlefield row drawn as one pile never scrolls.

use app_client::driver::{Page, Recording};
use app_client::{Client, Config, Input};
use beryl_protocol::ipc::FixtureMessage;
use beryl_protocol::protocol::{RowName, Side, ZoneName};
use beryl_protocol::testing::{ScriptBuilder, ViewBuilder};
use game_probe::story::{Body, Story};
use game_table::table::{Place, Scroller};
use glam::Vec2;
use kit_frame::frame::{Frame, Place as FramePlace, Role};
use kit_scene::hit::{bounds, hit};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Insets, Nav, PadEvent, Size, Tier};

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

/// The number of the hand card focus is on, after checking that its press point is inside
/// the window and reaches it.
fn focused_card(page: &mut Page) -> usize {
    let (focus, shown) = page.focus();
    let focus = focus.expect("something is focused");
    assert!(shown, "the focus highlight shows");
    let size = page.size();
    let frame = page.frame();
    let (index, element) = (frame.resolved.iter().enumerate())
        .find(|(_, element)| element.id == focus.id && element.place == focus.place)
        .expect("the focused card is drawn");
    assert_eq!(element.role, Role::Card);
    let press = focus.press;
    assert!(
        (0.0..size.width).contains(&press.x) && (0.0..size.height).contains(&press.y),
        "the press point {press} is inside the {size:?} window"
    );
    assert_eq!(
        hit(frame, press).map(|at| at as usize),
        Some(index),
        "a press at the press point reaches the focused card"
    );
    let name = frame.name(element.name);
    name.rsplit(' ')
        .next()
        .and_then(|number| number.parse().ok())
        .expect("a hand card's number")
}

#[test]
fn every_card_of_a_scrolled_hand_can_be_focused_in_turn() {
    for size in WINDOWS {
        let count = 60;
        let mut page = hand(count, size);
        // A desktop window's hand closes up to fit 60 cards, and a phone's scrolls.
        let scrolls = page.table().row_window(Scroller::Hand).scrolls();
        assert_eq!(scrolls, size.width < 600.0, "60 cards scroll only on a phone");
        page.nav(Nav::Right);
        page.still();
        let mut seen = vec![focused_card(&mut page)];
        // To the left end, and then along to the right end.
        for direction in [Nav::Left, Nav::Right] {
            for _ in 0..count {
                page.nav(direction);
                page.still();
                seen.push(focused_card(&mut page));
            }
        }
        let window = page.table().row_window(Scroller::Hand);
        assert!(!scrolls || window.first() > 0, "the hand scrolled to its right end");
        assert_eq!(window.after(), 0);
        let walk = &seen[seen.len() - count..];
        assert_eq!(
            walk,
            (0..count).collect::<Vec<_>>(),
            "each move right focuses the next card in a {size:?} window"
        );
        // Page Up pages the hand that holds the focus back toward its left end.
        let before = page.table().row_window(Scroller::Hand).first();
        page.nav(Nav::ScrollUp);
        page.still();
        assert!(!scrolls || page.table().row_window(Scroller::Hand).first() < before);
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
            let inside = rect.y >= area.y - 0.5 && rect.y + rect.height <= area.y + area.height + 0.5;
            (index, inside, rect.y)
        })
        .collect();
    rows.sort_by(|a, b| a.2.total_cmp(&b.2));
    rows.into_iter().map(|(index, inside, _)| (index, inside)).collect()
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
        assert_eq!(row.map(|row| row.1), Some(true), "the focused row is in view");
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
        assert!(paged < start - 1.0, "Page Down scrolls the list: {start} to {paged}");
        scroll(&mut client, Nav::ScrollUp, 4 * TICK);
        assert!((top(client.last_frame()) - start).abs() < 0.5, "Page Up scrolls it back");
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

