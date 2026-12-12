//! A frame check can tell whether the highlighted control fits. These journeys
//! also check that changing the window or leaving a page restores the right one.

use app_client::driver::Page;
use app_client::settings::FontScale;
use kit_ui::input::{Insets, KeyCode, Size, Window};
use vellum_inspect::locale::Locale;
use vellum_inspect::pages;
use vellum_inspect::runner::Test;
use vellum_protocol::protocol::Side;

fn start(window: Window, locale: Locale, font_scale: FontScale) -> Page {
    let mut page = Test {
        recording: "screen/start".to_owned(),
        seat: Side::YOU,
        size: window.size,
        scale: window.scale,
        profile: None,
        locale,
        font_scale,
    }
    .page()
    .unwrap();
    page.seek(&"end".parse().unwrap()).unwrap();
    page.still();
    page
}

fn check(page: &mut Page) {
    page.still();
    page.check();
}

fn down(page: &mut Page) {
    page.key(KeyCode::ArrowDown);
    check(page);
}

fn focus(page: &mut Page) -> String {
    page.client_mut().handoff()["focus"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn landscape() -> Window {
    Window {
        size_class: None,
        size: Size {
            width: 780.0,
            height: 360.0,
        },
        scale: 1.0,
        safe_area: Insets {
            left: 44.0,
            bottom: 21.0,
            ..Insets::default()
        },
    }
}

#[test]
fn each_home_action_restores_its_opener_in_long_and_japanese_locales() {
    for window in pages::pseudo_windows() {
        for locale in [Locale::Doubled, Locale::Japanese] {
            let mut page = start(window, locale, FontScale::Normal);
            check(&mut page);
            for (index, name) in ["Single Player", "Multiplayer", "Settings", "About"]
                .into_iter()
                .enumerate()
            {
                if index != 0 {
                    down(&mut page);
                }
                let locator = locale.translate_locator(&format!("button \"{name}\""));
                page.find(&locator);
                let opener = focus(&mut page);
                page.key(KeyCode::Enter);
                check(&mut page);
                assert!(page.try_find(&locator).is_err());
                page.key(KeyCode::Escape);
                check(&mut page);
                assert!(page.focus().1);
                assert_eq!(focus(&mut page), opener);
            }
        }
    }
}

#[test]
fn keyboard_cancels_the_resolution_list_then_restores_settings_on_home() {
    let regular = pages::pseudo_windows()
        .into_iter()
        .find(|window| window.size_class == Some(kit_base::data::profiles::SizeClass::Regular))
        .unwrap();
    for &scale in FontScale::ALL {
        let mut page = start(regular, Locale::English, scale);
        down(&mut page);
        down(&mut page);
        page.key(KeyCode::Enter);
        check(&mut page);
        page.key(KeyCode::Tab);
        check(&mut page);
        for name in ["FPS Limit", "Full Screen", "Resolution"] {
            down(&mut page);
            assert_eq!(focus(&mut page), name);
        }
        page.key(KeyCode::Enter);
        check(&mut page);
        down(&mut page);
        assert_eq!(focus(&mut page), "85%");

        page.key(KeyCode::Escape);
        check(&mut page);
        assert_eq!(focus(&mut page), "Resolution");
        page.key(KeyCode::Escape);
        check(&mut page);
        assert_eq!(focus(&mut page), "Settings");
        page.find("button \"Single Player\"");
    }
}

fn tap(page: &mut Page, locator: &str) {
    use glam::Vec2;
    use kit_ui::input::{Button, Input, Modifiers, Pointer, PointerKind, PointerPhase};
    let rect = page.find(locator).rect();
    assert!(
        rect.width >= 40.0 && rect.height >= 40.0,
        "{locator}: {rect:?}"
    );
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        page.give_input(app_client::Input::Device(Input::Pointer(Pointer {
            id: 1,
            kind: PointerKind::Touch,
            phase,
            position: Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0),
            button: Button::Primary,
            wheel: Vec2::ZERO,
            modifiers: Modifiers::default(),
        })));
    }
    check(page);
}

#[test]
fn a_tapped_invite_keeps_its_edit_above_the_keyboard_then_returns_by_controller() {
    use kit_base::data::profiles::SizeClass;
    use kit_ui::input::{Input, PadButton, PadEvent, TextChange};

    for portrait in pages::Windows::Class(SizeClass::Compact).windows() {
        if portrait.size.height < portrait.size.width {
            continue;
        }
        let mut page = start(portrait, Locale::English, FontScale::Percent150);
        tap(&mut page, "button \"Multiplayer\"");
        tap(&mut page, "button \"Join a table\"");
        tap(&mut page, "field \"invite code\"");
        let mut shortened = portrait;
        shortened.size.height -= 336.0;
        shortened.safe_area.bottom = 0.0;
        page.resize(shortened);
        check(&mut page);
        let field = page.find("field \"invite code\"").rect();
        let body = page.find("region \"menu body\"").rect();
        assert!(
            kit_scene::hit::contains(body, field),
            "{field:?} in {body:?}"
        );
        page.give_input(app_client::Input::Device(Input::Text(TextChange::Insert(
            "123456".to_owned(),
        ))));
        page.resize(landscape());
        check(&mut page);
        assert_eq!(page.field("invite code").text, "123456");
        let back = |page: &mut Page| {
            page.pad(PadEvent::Down(PadButton::East));
            page.pad(PadEvent::Up(PadButton::East));
            check(page);
        };
        back(&mut page);
        page.find("field \"invite code\"");
        back(&mut page);
        assert_eq!(focus(&mut page), "Join a table");
        back(&mut page);
        assert_eq!(focus(&mut page), "Multiplayer");
        assert!(page.focus().1);
    }
}

#[test]
fn a_mouse_can_open_the_directory_and_close_each_page_in_short_landscape() {
    let mut page = start(landscape(), Locale::English, FontScale::Percent150);
    page.resize(landscape());
    check(&mut page);
    for name in ["About", "Developer Tools"] {
        page.press(&format!("button \"{name}\""));
        check(&mut page);
    }
    page.find("button \"Gallery\"");
    for name in ["Developer Tools", "About"] {
        page.press("button \"close\"");
        check(&mut page);
        page.find(&format!("button \"{name}\""));
    }
}

#[test]
fn the_motion_list_keeps_its_choice_on_rotation_and_cancels_without_saving() {
    use kit_base::data::profiles::SizeClass;
    for portrait in pages::Windows::Class(SizeClass::Compact).windows() {
        if portrait.size.height < portrait.size.width {
            continue;
        }
        let mut page = start(portrait, Locale::English, FontScale::Percent150);
        down(&mut page);
        down(&mut page);
        page.key(KeyCode::Enter);
        check(&mut page);
        page.key(KeyCode::Tab);
        page.key(KeyCode::Tab);
        down(&mut page);
        assert_eq!(focus(&mut page), "Reduce Motion");
        page.key(KeyCode::Enter);
        check(&mut page);
        down(&mut page);
        let pending = focus(&mut page);
        page.resize(landscape());
        check(&mut page);
        assert_eq!(focus(&mut page), pending);
        page.key(KeyCode::Escape);
        check(&mut page);
        assert_eq!(focus(&mut page), "Reduce Motion");
        page.key(KeyCode::Enter);
        check(&mut page);
        assert_eq!(focus(&mut page), "System");
    }
}
