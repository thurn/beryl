//! One frame cannot check which recording and seat the host receives,
//! the size of the story inside its viewport, or the row restored on Back.

use super::amethyst::home;
use app_client::Input;
use app_client::command::Request;
use app_client::driver::{Duration, Page};
use app_client::stories::Source;
use app_screens::screens::{Screen, start};
use kit_ui::element::Action;
use kit_ui::input::{Insets, KeyCode, Nav, PadButton, PadEvent, Size, Window};
use vellum_protocol::protocol::{LossReason, OutcomeView, Side, Status};

fn directory() -> Page {
    let mut page = home();
    page.press("button \"About\"");
    page.still();
    page.press("button \"Developer Tools\"");
    page.still();
    page
}

fn pad(page: &mut Page, button: PadButton) {
    page.pad(PadEvent::Down(button));
    page.pad(PadEvent::Up(button));
    page.still();
}

#[test]
fn changing_the_public_screen_retains_the_panel_and_the_departing_rows() {
    let mut page = directory();
    page.give_input(Input::Recordings(vec!["sample".to_owned()]));
    page.still();
    let panel = page.frame().menu_faces[0].id;
    page.press("button \"Testing\"");
    page.step(Duration::from_millis(75));
    let frame = page.frame();
    assert_eq!(frame.menu_faces[0].id, panel);
    assert!(frame.menu_light.is_some());
    let old = frame
        .resolved
        .iter()
        .find(|node| frame.name(node.name) == "Export Bug Reports")
        .unwrap();
    assert!(!old.interactive && old.opacity > 0.0 && old.opacity < 1.0);
    page.find("region \"testing\"");
    page.still();
    page.press("button \"Back\"");
    page.still();
    assert_eq!(page.frame().menu_faces[0].id, panel);
    page.find("region \"start\"");
}

#[test]
fn cancel_leaves_an_untouched_search_but_finishes_a_real_edit_first() {
    let mut page = directory();
    page.give_input(Input::Stories(
        [Source::new(
            "story/kit_fx/glow",
            "story effect 393x759 phone\neffect glow 48,90 110x140\n",
        )]
        .into(),
    ));
    page.give_input(Input::Recordings(vec!["sample".to_owned()]));
    page.key(KeyCode::G);
    page.still();
    page.find("field \"story search\"");
    page.key(KeyCode::Escape);
    page.still();
    page.find("button \"Gallery\"");
    page.key(KeyCode::T);
    page.still();
    pad(&mut page, PadButton::East);
    page.find("button \"Testing\"");
    page.key(KeyCode::G);
    page.still();
    page.give_input(Input::Device(kit_ui::input::Input::Text(
        kit_ui::input::TextChange::Insert("glow".to_owned()),
    )));
    page.still();
    assert_eq!(page.field("story search").text, "glow");
    page.key(KeyCode::Escape);
    page.still();
    page.find("button \"story/kit_fx/glow\"");
    page.key(KeyCode::Escape);
    page.still();
    page.find("button \"Gallery\"");
}

#[test]
fn a_large_recording_library_pages_through_matches_and_restarts_on_search() {
    let mut page = directory();
    let names = (0..4_000).map(|index| format!("game/{index:04}"));
    page.give_input(Input::Recordings(names.collect()));
    page.key(KeyCode::T);
    page.still();
    page.find("button \"game/0000\"");
    assert!(page.try_find("button \"game/0064\"").is_err());
    page.press("button \"Next page\"");
    page.still();
    assert_eq!(page.client_mut().handoff()["focus"], "filter");
    page.press("button \"game/0064\"");
    page.still();
    pad(&mut page, PadButton::East);
    assert_eq!(page.client_mut().handoff()["focus"], "game/0064");
    page.press("button \"Previous page\"");
    page.still();
    page.find("button \"game/0000\"");
    page.press("button \"Next page\"");
    page.still();
    page.type_text("field \"filter\"", "3999");
    page.still();
    page.find("button \"game/3999\"");
    assert!(page.try_find("button \"Next page\"").is_err());
    assert!(page.try_find("button \"Previous page\"").is_err());
}

#[test]
fn filtering_a_long_list_then_replaying_preserves_the_seat_and_scroll_position() {
    let mut page = directory();
    let names = (0..50)
        .map(|index| format!("scenario/{index:02}"))
        .chain(["other".to_owned()]);
    page.give_input(Input::Recordings(names.collect()));
    page.key(KeyCode::T);
    page.still();
    page.type_text("field \"filter\"", "SCENARIO");
    page.still();
    assert!(page.try_find("button \"other\"").is_err());
    for _ in 0..24 {
        page.nav(Nav::Down);
    }
    page.still();
    let name = page.client_mut().handoff()["focus"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(name.starts_with("scenario/"), "{name}");
    let y = page.focus().0.unwrap().rect.y;
    pad(&mut page, PadButton::South);
    page.find("button \"Replay\"");
    assert!(
        !std::iter::from_fn(|| page.next_request()).any(|r| matches!(r, Request::Replay { .. }))
    );
    page.press("toggle \"Them\"");
    page.still();
    page.press("button \"Replay\"");
    assert!(std::iter::from_fn(|| page.next_request()).any(|r| r
        == Request::Replay {
            name: name.clone(),
            seat: Side::OPPONENT
        }));
    assert_eq!(page.client_mut().screen(), Screen::Game);
    // The first view in a replay can be the first board since launch.
    // It must not discard the return path as a resumed match would.
    let mut replay = vellum_protocol::testing::ViewBuilder::sample().update();
    replay.view.status = Status::Thinking;
    page.give_input(Input::Update(Box::new(replay.clone())));
    page.still();
    assert!(page.frame().menu_faces.is_empty());
    replay.view.status = Status::Over {
        outcome: OutcomeView::Win {
            winner: Side::YOU,
            reason: LossReason::Concede,
            by: None,
        },
    };
    page.give_input(Input::Update(Box::new(replay)));
    page.still();
    // This is the same request the result screen sends after a match.
    page.client_mut()
        .dispatch(&Action::new(start::Message::Open(Screen::Start)));
    page.still();
    assert_eq!(page.client_mut().screen(), Screen::Testing);
    page.find("button \"Replay\"");
    pad(&mut page, PadButton::East);
    assert_eq!(page.field("filter").text, "SCENARIO");
    assert_eq!(page.client_mut().handoff()["focus"], name);
    assert!((page.focus().0.unwrap().rect.y - y).abs() < 1.0);
}

#[test]
fn a_removed_recording_cannot_replay_the_replacement_at_its_index() {
    let mut page = directory();
    page.give_input(Input::Recordings(vec!["old".to_owned()]));
    page.key(KeyCode::T);
    page.still();
    page.press("button \"old\"");
    page.still();
    page.give_input(Input::Recordings(vec!["replacement".to_owned()]));
    page.still();
    page.find("text \"No matching names\"");
    assert!(page.try_find("button \"Replay\"").is_err());
    page.press("button \"Back\"");
    page.still();
    page.find("button \"replacement\"");
    page.type_text("field \"filter\"", "missing");
    page.still();
    page.find("text \"No matching names\"");
    page.press("button \"Back\"");
    page.still();
    page.find("button \"Gallery\"");
    assert!(
        !std::iter::from_fn(|| page.next_request()).any(|r| matches!(r, Request::Replay { .. }))
    );
}

#[test]
fn a_story_retains_its_authored_window_and_fits_the_preview_after_rotation() {
    let mut page = directory();
    page.give_input(Input::Stories([
        Source::new("story/kit_ui/example","story element 1440x900 desktop\nbutton \"Sample\" #1 25,25 120x50 | widget=button\n"),
        Source::new("story/kit_fx/glow","story effect 393x759 phone\neffect glow 48,90 110x140\n"),
    ].into()));
    page.give_input(Input::Recordings(vec!["sample".to_owned()]));
    page.key(KeyCode::T);
    page.still();
    page.press("button \"Stories\"");
    page.still();
    assert!(page.frame().inset.is_none());
    page.type_text("field \"story search\"", "examp");
    page.still();
    assert!(page.try_find("button \"story/kit_fx/glow\"").is_err());
    page.key(KeyCode::ArrowDown);
    page.key(KeyCode::Enter);
    page.still();
    page.resize(Window {
        size: Size {
            width: 780.0,
            height: 360.0,
        },
        scale: page.scale(),
        safe_area: Insets::default(),
        size_class: None,
    });
    page.still();
    let bounds = page.find("region \"Story preview\"").rect();
    let scale = page.scale();
    let inset = page.frame().inset.as_ref().unwrap();
    assert_eq!(
        inset.size,
        Size {
            width: 1440.0,
            height: 900.0
        }
    );
    let viewport = inset.viewport;
    assert!(viewport.width > 0.0 && viewport.height > 0.0);
    assert!((viewport.width / viewport.height - 1.6).abs() < 0.01);
    assert!(
        viewport.width <= bounds.width * scale + 1.0
            && viewport.height <= bounds.height * scale + 1.0
    );
    page.nav(Nav::Cancel);
    page.still();
    assert_eq!(page.client_mut().handoff()["focus"], "story/kit_ui/example");
    assert_eq!(page.field("story search").text, "examp");
    assert!(page.frame().inset.as_ref().unwrap().viewport.width <= 0.0);
    page.press("button \"Back\"");
    page.still();
    assert_eq!(page.client_mut().handoff()["focus"], "Stories");
}
