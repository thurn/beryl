//! Frame checks cannot inspect what is sent to the host or replay its failure.
use super::{
    FIELD, Input, KeyCode, PointerPhase, Request, SIZE, SUBMIT, Vec2, mouse, open, requests, saves,
};
use crate::amethyst::home;
use kit_ui::input::{Nav, Rect};

#[test]
fn the_menu_yields_the_whole_frame_for_a_drag_and_keeps_a_failed_draft() {
    let mut page = home();
    open(&mut page);
    let freezes = requests(&mut page)
        .into_iter()
        .filter(|r| matches!(r, Request::FreezeFrame))
        .count();
    assert_eq!(freezes, 1);
    page.press("button \"Drag to select\"");
    page.still();
    assert!(page.try_find("button \"Whole window\"").is_err());
    page.find("button \"Single Player\"");
    page.nav(Nav::Cancel);
    page.still();
    page.press("button \"Drag to select\"");
    page.still();
    // Drag across a live button in the captured image. Only the report
    // may see this press, even though the button is visible again.
    let rect = page.find("button \"Single Player\"").rect();
    let from = Vec2::new(rect.x.ceil() + 10.0, rect.y.ceil() + 10.0);
    mouse(&mut page, PointerPhase::Down, from);
    mouse(&mut page, PointerPhase::Up, from + Vec2::new(400.0, 200.0));
    page.still();
    page.type_text(FIELD, "The label is clipped.");
    page.press("toggle \"AI play\"");
    page.press(SUBMIT);
    let sent = saves(&mut page);
    assert_eq!(
        sent,
        vec![Request::SaveBug {
            description: "The label is clipped.".into(),
            ai: true,
            region: Rect {
                x: from.x,
                y: from.y,
                width: 400.0,
                height: 200.0
            },
            window: SIZE,
        }]
    );
    page.give_input(Input::BugSaved(Err("The disk is full.".into())));
    page.still();
    page.find("text \"The disk is full.\"");
    assert_eq!(page.field("description").text, "The label is clipped.");
    page.chord("Cmd+Return");
    assert_eq!(saves(&mut page), sent);
    page.give_input(Input::BugSaved(Ok(())));
    page.still();
    assert_eq!(page.client_mut().handoff()["focus"], "Single Player");
}

#[test]
fn closing_a_menu_report_never_submits_the_draft() {
    let mut page = home();
    open(&mut page);
    assert_eq!(page.client_mut().handoff()["focus"], "Whole window");
    page.nav(Nav::Confirm);
    page.still();
    page.type_text(FIELD, "An unfinished thought.");
    page.key(KeyCode::Escape);
    page.still();
    page.find("button \"Single Player\"");
    assert!(saves(&mut page).is_empty());
}
