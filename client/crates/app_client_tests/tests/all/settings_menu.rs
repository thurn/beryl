//! A single frame cannot show whether changing a setting kept the right
//! scroll position, closed its list or saved an independent host preference.

mod bindings;
mod preferences;

use super::amethyst::home;
use super::flat_layer::find;
use app_client::command::Request;
use app_client::driver::Page;
use app_client::settings::{FontScale, RenderScale, Settings, WindowMode, WindowSize};
use app_screens::screens::settings::Message;
use kit_frame::frame::{Role, StateBits};
use kit_ui::element::Action;
use kit_ui::input::{KeyCode, Nav};

fn page() -> Page {
    let mut page = home();
    page.nav(Nav::Down);
    page.nav(Nav::Down);
    page.nav(Nav::Confirm);
    focused(&mut page, "Auto Tap");
    page
}

fn focused(page: &mut Page, name: &str) {
    page.still();
    assert_eq!(page.client_mut().handoff()["focus"], name);
    let body = page.find("region \"menu body\"").rect();
    let row = page.focus().0.unwrap().rect;
    assert!(row.y >= body.y && row.y + row.height <= body.y + body.height);
}

fn saved(page: &mut Page) -> Option<Settings> {
    std::iter::from_fn(|| page.client_mut().next_request())
        .filter_map(|request| match request {
            Request::SaveSettings(settings) => Some(settings),
            _ => None,
        })
        .last()
}

#[test]
fn section_navigation_and_help_keep_gameplay_and_graphics_on_one_page() {
    let mut page = page();
    assert!(page.try_find("button \"Gameplay\"").is_err());
    let top = page.find("button \"close\"").rect();
    page.nav(Nav::Right);
    focused(&mut page, "Auto Tap info");
    page.nav(Nav::Confirm);
    page.still();
    page.find("text \"Pays mana costs for you.\"");
    assert!(saved(&mut page).is_none());
    page.nav(Nav::Left);
    page.nav(Nav::Confirm);
    assert!(!saved(&mut page).unwrap().stops.auto_tap);
    page.key(KeyCode::Tab);
    focused(&mut page, "Quality Level");
    page.key(KeyCode::Tab);
    focused(&mut page, "Font Scale");
    assert_eq!(page.find("button \"close\"").rect(), top);
    page.nav(Nav::Cancel);
    focused(&mut page, "Settings");
}

#[test]
fn resolution_switches_between_independent_render_scale_and_window_size_choices() {
    let mut page = page();
    page.key(KeyCode::Tab);
    page.nav(Nav::Down);
    page.nav(Nav::Down);
    focused(&mut page, "Full Screen");
    page.nav(Nav::Down);
    focused(&mut page, "Resolution");
    page.nav(Nav::Confirm);
    page.nav(Nav::Down);
    page.nav(Nav::Confirm);
    focused(&mut page, "Resolution");
    assert_eq!(
        saved(&mut page).unwrap().render_scale,
        RenderScale::Percent85
    );
    page.nav(Nav::Up);
    focused(&mut page, "Full Screen");
    page.nav(Nav::Confirm);
    focused(&mut page, "Full Screen");
    assert_eq!(saved(&mut page).unwrap().window_mode, WindowMode::Windowed);
    page.nav(Nav::Down);
    page.nav(Nav::Confirm);
    page.nav(Nav::Down);
    page.nav(Nav::Down);
    page.nav(Nav::Confirm);
    focused(&mut page, "Resolution");
    assert_eq!(saved(&mut page).unwrap().window_size, WindowSize::Hd1080);
    page.nav(Nav::Up);
    page.nav(Nav::Confirm);
    focused(&mut page, "Full Screen");
    let saved = saved(&mut page).unwrap();
    assert_eq!(saved.window_mode, WindowMode::Fullscreen);
    assert_eq!(saved.window_size, WindowSize::Hd1080);
    assert_eq!(saved.render_scale, RenderScale::Percent85);
    page.nav(Nav::Down);
    page.nav(Nav::Confirm);
    page.still();
    let frame = page.frame();
    assert!(
        frame.resolved[find(frame, Role::MenuItem, "85%")]
            .state
            .has(StateBits::SELECTED)
    );
    page.nav(Nav::Cancel);
    focused(&mut page, "Resolution");
}

#[test]
fn enlarging_text_reflows_around_the_font_scale_row() {
    let mut page = page();
    page.key(KeyCode::Tab);
    page.key(KeyCode::Tab);
    focused(&mut page, "Font Scale");
    let row = page.focus().0.unwrap().rect;
    page.nav(Nav::Confirm);
    for _ in 0..3 {
        page.nav(Nav::Down);
    }
    page.nav(Nav::Confirm);
    focused(&mut page, "Font Scale");
    assert_eq!(saved(&mut page).unwrap().font_scale, FontScale::Percent150);
    let current = page.focus().0.unwrap().rect;
    assert!((row.y - current.y).abs() <= current.height);
    page.nav(Nav::Down);
    focused(&mut page, "Reduce Motion");
}

#[test]
fn enhanced_stays_visible_but_disabled_on_an_unsupported_renderer() {
    let mut page = page();
    page.client_mut()
        .dispatch(&Action::new(Message::EnhancedAvailable(false)));
    page.key(KeyCode::Tab);
    focused(&mut page, "Quality Level");
    page.find("text \"Enhanced unavailable\"");
    page.nav(Nav::Confirm);
    page.still();
    let frame = page.frame();
    assert!(
        frame.resolved[find(frame, Role::MenuItem, "Enhanced")]
            .state
            .has(StateBits::DISABLED)
    );
}

#[test]
fn the_controller_backs_out_of_the_resolution_list_before_leaving_settings() {
    use kit_ui::input::{NavPhase, PadButton, PadDirection, PadEvent, PadMove, PadStick};
    let mut page = home();
    let press = |page: &mut Page, button| {
        page.pad(PadEvent::Down(button));
        page.pad(PadEvent::Up(button));
        page.still();
    };
    let down = |page: &mut Page| {
        for phase in [NavPhase::Down, NavPhase::Up] {
            page.pad(PadEvent::Move(PadMove {
                stick: PadStick::DPad,
                direction: PadDirection::Down,
                phase,
            }));
        }
    };
    down(&mut page);
    down(&mut page);
    press(&mut page, PadButton::South);
    focused(&mut page, "Auto Tap");
    press(&mut page, PadButton::RightShoulder);
    focused(&mut page, "Quality Level");
    for name in ["FPS Limit", "Full Screen", "Resolution"] {
        down(&mut page);
        focused(&mut page, name);
    }
    press(&mut page, PadButton::South);
    down(&mut page);
    focused(&mut page, "85%");
    press(&mut page, PadButton::East);
    focused(&mut page, "Resolution");
    assert!(saved(&mut page).is_none());
    press(&mut page, PadButton::East);
    focused(&mut page, "Settings");
}
