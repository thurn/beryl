//! Layout checks cannot inspect the host requests, change the recording list
//! midway through a visit or follow a shortcut back to the directory.

use super::amethyst::home;
use app_client::Input;
use app_client::command::Request;
use app_client::driver::Page;
use app_client::settings::{FontScale, Settings};
use glam::Vec2;
use kit_ui::input::{Insets, KeyCode, Nav, PadButton, PadEvent, Size, Window};

fn open_tools(page: &mut Page) {
    page.press("button \"About\"");
    page.still();
    page.press("button \"Developer Tools\"");
    page.still();
}

fn exports(page: &mut Page) -> usize {
    std::iter::from_fn(|| page.next_request())
        .filter(|r| matches!(r, Request::ExportBugs))
        .count()
}

#[test]
fn about_follows_the_host_version_and_scrolls_through_the_license_notices() {
    let mut page = home();
    page.client_mut().set_build_commit("abcd123456789");
    page.press("button \"About\"");
    page.still();
    page.find("text \"abcd123\"");
    page.give_input(Input::Version(412));
    page.still();
    page.find("text \"v412\"");
    page.find("text \"Credits\"");
    assert!(page.tree().contains("Not Jam Music Pack"));
    let body = page.find("region \"menu body\"").rect();
    let point = Vec2::new(body.x + body.width / 2.0, body.y + body.height / 2.0);
    page.wheel(point, Vec2::new(0.0, -8000.0));
    page.still();
    let licenses = page.find("text \"Licenses\"").rect();
    assert!(licenses.y >= body.y && licenses.y < body.y + body.height);
    let tree = page.tree();
    assert!(tree.contains("Apache-2.0"));
    assert!(tree.contains("MIT License"));
    page.nav(Nav::Cancel);
    page.still();
    assert_eq!(page.client_mut().handoff()["focus"], "About");
}

#[test]
fn the_host_commit_and_release_stay_in_the_column_with_large_type() {
    let mut page = home().with_font_scale(FontScale::Percent150);
    page.still();
    page.client_mut().set_build_commit("abd6574f532eee");
    page.give_input(Input::Version(12345));
    page.press("button \"About\"");
    page.still();
    page.resize(Window {
        size: Size {
            width: 780.0,
            height: 360.0,
        },
        safe_area: Insets::default(),
        scale: page.scale(),
        size_class: None,
    });
    page.still();
    let width = page.find("button \"Developer Tools\"").rect();
    for name in ["Vellum", "v12345", "abd6574"] {
        let part = page.find(&format!("text \"{name}\"")).rect();
        assert!(part.x >= width.x && part.x + part.width <= width.x + width.width);
    }
}

#[test]
fn a_missing_recording_list_disables_the_shortcut_and_export_requires_a_press() {
    let mut page = home();
    open_tools(&mut page);
    assert!(page.try_find("button \"Testing\"").is_err());
    page.key(KeyCode::T);
    page.still();
    page.find("button \"Gallery\"");
    page.key(KeyCode::G);
    page.still();
    page.find("region \"gallery\"");
    page.nav(Nav::Cancel);
    page.still();
    page.find("button \"Export Bug Reports\"");
    assert_eq!(exports(&mut page), 0);
    page.press("button \"Export Bug Reports\"");
    page.still();
    assert_eq!(exports(&mut page), 1);
    page.find("button \"Gallery\"");
    page.nav(Nav::Cancel);
    page.still();
    assert_eq!(page.client_mut().handoff()["focus"], "Developer Tools");
}

#[test]
fn available_recordings_add_testing_and_back_restores_the_tool_that_opened_it() {
    let mut page = home();
    open_tools(&mut page);
    page.give_input(Input::Recordings(vec!["sample".to_owned()]));
    page.still();
    page.press("button \"Testing\"");
    page.still();
    page.find("region \"testing\"");
    page.press("button \"Back\"");
    page.still();
    assert_eq!(page.client_mut().handoff()["focus"], "Testing");
    page.key(KeyCode::T);
    page.still();
    page.type_text("field \"filter\"", "sam");
    // The first Cancel finishes editing. The second leaves the tool.
    page.nav(Nav::Cancel);
    page.still();
    page.find("region \"testing\"");
    page.nav(Nav::Cancel);
    page.still();
    page.find("button \"Testing\"");
    page.give_input(Input::Recordings(Vec::new()));
    page.still();
    assert!(page.try_find("button \"Testing\"").is_err());
    page.find("button \"Gallery\"");
}

#[test]
fn tool_shortcuts_respect_rebindings_and_only_open_from_the_directory() {
    let mut page = home();
    let mut settings = Settings::default();
    settings
        .input
        .keyboard
        .insert("start_gallery".into(), Some("K".into()));
    settings
        .input
        .controller
        .insert("start_testing".into(), Some("west".into()));
    page.give_input(Input::Settings(settings));
    page.give_input(Input::Recordings(vec!["sample".to_owned()]));
    page.key(KeyCode::K);
    page.still();
    open_tools(&mut page);
    page.key(KeyCode::G);
    page.still();
    page.find("button \"Gallery\"");
    page.key(KeyCode::K);
    page.still();
    page.find("region \"gallery\"");
    page.press("button \"Back\"");
    page.still();
    page.pad(PadEvent::Down(PadButton::West));
    page.pad(PadEvent::Up(PadButton::West));
    page.still();
    page.find("region \"testing\"");
}
