//! The settings sheet (docs/vellum-3d.md, "The flat layer"): the gear that opens it, its tabs
//! and the settings each shows, the music slider that saves a level, concede only in a game,
//! and Escape that closes it.

use app_client::Client;
use app_client::command::Request;
use app_screens::screens::settings::{Message as SettingsMessage, Tab};
use kit_ui::element::Action;
use kit_ui::input::{Input as DeviceInput, Insets, Size};

use app_client::Input;
use app_screens::screens::Screen;
use glam::Vec2;
use kit_base::tokens::size;
use kit_frame::frame::{Role, StateBits};
use kit_ui::input::{Key, KeyCode, KeyPhase, Modifiers, PointerPhase};

use super::flat_layer::{centre, client, deciding, edges, find, pointer, prompt};

/// The names of the buttons and sliders the client's latest frame shows.
fn controls(client: &mut Client) -> Vec<String> {
    let frame = client.frame(1);
    frame
        .resolved
        .iter()
        .filter(|element| matches!(element.role, Role::Button | Role::Slider | Role::Toggle))
        .map(|element| frame.name(element.name).to_owned())
        .collect()
}

/// Presses the control of `role` named `name`, first scrolling the sheet's rows until it is in
/// view when it is one of them.
fn click(client: &mut Client, role: Role, name: &str) {
    for _ in 0..20 {
        let frame = client.frame(1);
        let target = centre(frame, find(frame, role, name));
        let Some(rows) =
            (frame.resolved.iter()).position(|element| frame.name(element.name) == "settings rows")
        else {
            break;
        };
        let (_, top, _, bottom) = edges(frame, rows);
        if target.y <= bottom && target.y >= top {
            break;
        }
        let mut wheel = pointer(PointerPhase::Wheel, centre(frame, rows));
        if let Input::Device(DeviceInput::Pointer(pointer)) = &mut wheel {
            pointer.wheel = Vec2::new(0.0, if target.y > bottom { -80.0 } else { 80.0 });
        }
        client.handle(wheel);
    }
    let frame = client.frame(1);
    let at = centre(frame, find(frame, role, name));
    client.handle(pointer(PointerPhase::Down, at));
    client.handle(pointer(PointerPhase::Up, at));
}

fn in_game() -> Client {
    let mut client = client();
    client.handle(deciding(prompt("Pay {1}{U}")));
    client
}

#[test]
fn the_gear_opens_the_settings_sheet() {
    let mut client = in_game();
    assert!(!controls(&mut client).contains(&"Gameplay".to_owned()));
    click(&mut client, Role::Button, "Settings");
    let names = controls(&mut client);
    for name in ["Gameplay", "Graphics", "Audio", "Input", "Concede", "close"] {
        assert!(
            names.contains(&name.to_owned()),
            "{name} is missing: {names:?}"
        );
    }
}

/// The controls each tab shows in a wide window, in the order of the settings list.
const WIDE_TABS: [(&str, &[&str]); 3] = [
    (
        "Gameplay",
        &[
            "Auto Tap",
            "Auto Order Triggered Abilities",
            "Auto Choose Replacement Effects",
            "Full Control",
            "Language",
            "Send crash reports",
            "Send gameplay logs",
        ],
    ),
    (
        "Graphics",
        &[
            "Quality Level: Automatic",
            "Quality Level: Baseline",
            "Quality Level: Enhanced",
            "FPS Limit: Display",
            "Full Screen: Windowed",
            "Resolution: 100%",
            "Font Scale: 150%",
            "Reduce Motion: System",
            "Colourblind indicators",
            "FPS monitor",
        ],
    ),
    (
        "Audio",
        &["Master", "Music", "Effects", "Mute", "Mute in background"],
    ),
];

#[test]
fn each_tab_shows_its_settings_and_concede_stays_on_every_tab() {
    let mut client = in_game();
    click(&mut client, Role::Button, "Settings");
    let mut seen = Vec::new();
    for (tab, fields) in WIDE_TABS {
        click(&mut client, Role::Button, tab);
        let names = controls(&mut client);
        for field in fields {
            assert!(
                names.contains(&(*field).to_owned()),
                "{tab}: no {field} in {names:?}"
            );
        }
        // A press on a tab changes the controls: no other tab's settings are shown.
        for (other, fields) in WIDE_TABS.iter().filter(|(other, _)| *other != tab) {
            for field in *fields {
                assert!(
                    !names.contains(&(*field).to_owned()),
                    "{tab} shows {other}'s {field}"
                );
            }
        }
        assert!(names.contains(&"Concede".to_owned()), "{tab}: {names:?}");
        seen.push(names);
    }
    click(&mut client, Role::Button, "Input");
    let names = controls(&mut client);
    assert!(names.contains(&"Concede".to_owned()), "{names:?}");
    for fields in WIDE_TABS.iter().flat_map(|(_, fields)| fields.iter()) {
        assert!(!names.contains(&(*fields).to_owned()), "{names:?}");
    }
    let frame = client.frame(1);
    find(frame, Role::Text, "Keyboard");
    find(frame, Role::Text, "Controller");
}

#[test]
fn a_compact_window_omits_the_settings_its_system_decides() {
    let mut client = in_game();
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 390.0,
            height: 844.0,
        },
        scale: 3.0,
        safe_area: Insets::default(),
    }));
    client.dispatch(&Action::new(SettingsMessage::Open));
    let names = controls(&mut client);
    for tab in ["Gameplay", "Graphics", "Audio", "Input"] {
        assert!(names.contains(&tab.to_owned()), "{names:?}");
    }
    click(&mut client, Role::Button, "Graphics");
    let names = controls(&mut client);
    assert!(
        names.contains(&"Quality Level: Baseline".to_owned()),
        "{names:?}"
    );
    assert!(names.contains(&"Font Scale: 100%".to_owned()), "{names:?}");
    for absent in [
        "FPS Limit: Display",
        "Full Screen: Windowed",
        "Resolution: 100%",
    ] {
        assert!(!names.contains(&absent.to_owned()), "{absent}: {names:?}");
    }
    click(&mut client, Role::Button, "Audio");
    let names = controls(&mut client);
    assert!(names.contains(&"Mute".to_owned()), "{names:?}");
    assert!(
        !names.contains(&"Mute in background".to_owned()),
        "{names:?}"
    );
    for name in ["Log", "Report bug", "Concede"] {
        assert!(names.contains(&name.to_owned()), "{name}: {names:?}");
    }
}

#[test]
fn tab_reaches_every_binding_cell_in_order_across_window_sizes() {
    use game_manual::manual::bindings::{LOBBY, TABLE};
    use game_manual::manual::commands::{COMMANDS, Scope};
    use kit_base::data::input::CONTEXTS;
    use kit_scene::hit::{bounds, visible_bounds};

    let words = game_table::words::english();
    for (width, height, target) in [(1600.0, 900.0, 24.0), (390.0, 844.0, 40.0)] {
        let mut client = in_game();
        client.handle(Input::Device(DeviceInput::Surface {
            size: Size { width, height },
            scale: 2.0,
            safe_area: Insets::default(),
        }));
        let mut expected = Vec::new();
        for &context in CONTEXTS {
            for action in client
                .data()
                .input
                .actions
                .iter()
                .filter(|action| action.context == context)
            {
                for device in ["Keyboard", "Controller"] {
                    expected.push(format!("{} ({device})", action.label));
                }
            }
            let scope = match context {
                TABLE => Some(Scope::Table),
                LOBBY => Some(Scope::Lobby),
                _ => None,
            };
            if let Some(scope) = scope {
                for command in COMMANDS
                    .iter()
                    .filter(|command| command.scope == scope && command.key.is_some())
                {
                    let label = command.label_text(&words);
                    for device in ["Keyboard", "Controller"] {
                        expected.push(format!("{label} ({device})"));
                    }
                }
            }
        }
        expected.push("Reset".to_owned());
        client.dispatch(&Action::new(SettingsMessage::Open));
        click(&mut client, Role::Button, "Input");
        let frame = client.frame(1);
        let reset = &frame.resolved[find(frame, Role::Button, "Reset")];
        assert!(
            !reset.interactive,
            "the last row starts below the scroll area"
        );
        let mut seen = Vec::new();
        // Close, the tabs and the sheet's quick actions can take focus too.
        for now in 2..(expected.len() as u64 + 12) {
            client.handle(Input::Device(DeviceInput::Key(Key {
                code: KeyCode::Tab,
                phase: KeyPhase::Down,
                modifiers: Modifiers::default(),
            })));
            let frame = client.frame(now);
            let Some(element) = frame.resolved.iter().find(|element| {
                element.state.has(StateBits::FOCUSED) && element.role == Role::Button
            }) else {
                continue;
            };
            let name = frame.name(element.name);
            if !expected.iter().any(|cell| cell == name) {
                continue;
            }
            let rect = bounds(element);
            assert!(
                rect.width >= target && rect.height >= target,
                "{name}: {rect:?}"
            );
            assert!(
                visible_bounds(element).is_some_and(|shown| shown.height >= target),
                "{name} in {width}x{height} is outside the scroll area"
            );
            seen.push(name.to_owned());
            if name == "Reset" {
                break;
            }
        }
        assert_eq!(seen, expected, "{width}x{height}");
    }
}

#[test]
fn input_tab_still_shows_saved_manual_table_shortcuts() {
    let mut client = in_game();
    client.set_looking(true);
    let mut settings = app_client::settings::Settings::default();
    settings
        .input
        .keyboard
        .insert("library.draw".to_owned(), Some("F11".to_owned()));
    client.handle(Input::Settings(settings));
    client.dispatch(&Action::new(SettingsMessage::Open));
    click(&mut client, Role::Button, "Input");
    let frame = client.frame(1);
    find(frame, Role::Text, "Table");
    for _ in 0..160 {
        let frame = client.frame(1);
        let draw = find(frame, Role::Button, "Draw (Keyboard)");
        let target = centre(frame, draw);
        let rows = frame
            .resolved
            .iter()
            .position(|element| frame.name(element.name) == "settings rows")
            .expect("settings rows");
        let (_, top, _, bottom) = edges(frame, rows);
        if frame.resolved[draw].interactive && target.y <= bottom - 4.0 && target.y >= top + 4.0 {
            break;
        }
        let mut wheel = pointer(PointerPhase::Wheel, centre(frame, rows));
        if let Input::Device(DeviceInput::Pointer(pointer)) = &mut wheel {
            pointer.wheel = Vec2::new(
                0.0,
                if target.y > bottom - 4.0 {
                    -160.0
                } else {
                    160.0
                },
            );
        }
        client.handle(wheel);
    }
    let frame = client.frame(1);
    let draw = find(frame, Role::Button, "Draw (Keyboard)");
    let label: String = frame
        .lines
        .iter()
        .filter(|line| line.element as usize == draw)
        .map(|line| frame.name(line.words))
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(label, "F11");
}

#[test]
fn explanation_toggles_with_pointer_and_keyboard() {
    let mut client = in_game();
    click(&mut client, Role::Button, "Settings");
    let visible = |client: &mut Client| {
        let frame = client.frame(1);
        frame.resolved.iter().any(|element| {
            element.role == Role::Text && frame.name(element.name) == "Pays mana costs for you."
        })
    };
    assert!(!visible(&mut client));
    click(&mut client, Role::Button, "Auto Tap info");
    assert!(visible(&mut client));
    click(&mut client, Role::Button, "Auto Tap info");
    assert!(!visible(&mut client));
    for _ in 0..30 {
        let frame = client.frame(1);
        let info = &frame.resolved[find(frame, Role::Button, "Auto Tap info")];
        if info.state.has(StateBits::FOCUSED) {
            break;
        }
        client.handle(super::elements::key(KeyCode::Tab, Modifiers::default()));
    }
    let frame = client.frame(1);
    assert!(
        frame.resolved[find(frame, Role::Button, "Auto Tap info")]
            .state
            .has(StateBits::FOCUSED)
    );
    client.handle(super::elements::key(KeyCode::Enter, Modifiers::default()));
    assert!(visible(&mut client));
    client.handle(super::elements::key(KeyCode::Enter, Modifiers::default()));
    assert!(!visible(&mut client));
}

#[test]
fn choosing_a_language_saves_it_and_closes_the_list() {
    use app_client::settings::Locale;
    let mut client = in_game();
    click(&mut client, Role::Button, "Settings");
    assert!(!controls(&mut client).contains(&"Language: Deutsch".to_owned()));
    click(&mut client, Role::Button, "Language");
    click(&mut client, Role::Button, "Language: Deutsch");
    assert_eq!(
        saved(&mut client).map(|s| s.locale),
        Some(Some(Locale::German))
    );
    assert!(!controls(&mut client).contains(&"Language: Deutsch".to_owned()));
}

#[test]
fn dragging_the_music_slider_saves_the_new_level() {
    let mut client = in_game();
    client.dispatch(&Action::new(SettingsMessage::Open));
    click(&mut client, Role::Button, "Audio");
    let frame = client.frame(1);
    let slider = find(frame, Role::Slider, "Music");
    let (left, _, right, _) = edges(frame, slider);
    let y = centre(frame, slider).y;
    // The right end of the track is level 100; the music starts at 35.
    let end = Vec2::new(right - size::SLIDER_THUMB / 2.0, y);
    client.handle(pointer(PointerPhase::Down, Vec2::new(left + 60.0, y)));
    client.handle(pointer(PointerPhase::Move, end));
    client.handle(pointer(PointerPhase::Up, end));
    let saved = std::iter::from_fn(|| client.next_request())
        .filter_map(|request| match request {
            Request::SaveSettings(settings) => Some(settings.music),
            _ => None,
        })
        .last();
    assert_eq!(saved, Some(100));
}

#[test]
fn dragging_the_master_slider_saves_the_level_and_sends_it_to_the_audio() {
    let mut client = in_game();
    client.dispatch(&Action::new(SettingsMessage::Open));
    click(&mut client, Role::Button, "Audio");
    let frame = client.frame(1);
    let slider = find(frame, Role::Slider, "Master");
    let (left, _, right, _) = edges(frame, slider);
    let y = centre(frame, slider).y;
    // The master starts at 100, so drag to the middle of the track.
    let end = Vec2::new(f32::midpoint(left, right), y);
    client.handle(pointer(PointerPhase::Down, Vec2::new(right - 60.0, y)));
    client.handle(pointer(PointerPhase::Move, end));
    client.handle(pointer(PointerPhase::Up, end));
    let requests: Vec<_> = std::iter::from_fn(|| client.next_request()).collect();
    let saved = requests.iter().rev().find_map(|request| match request {
        Request::SaveSettings(settings) => Some(settings.master),
        _ => None,
    });
    let saved = saved.expect("the slider saved");
    assert!((30..=70).contains(&saved), "{saved}");
    let sent = requests.iter().rev().find_map(|request| match request {
        Request::Audio { master, .. } => Some(*master),
        _ => None,
    });
    assert_eq!(sent, Some(saved));
}

#[test]
fn concede_asks_to_confirm_and_closing_the_sheet_puts_it_back() {
    use app_client::command::SessionCommand;
    let concessions = |client: &mut Client| {
        std::iter::from_fn(|| client.next_command())
            .filter(|command| matches!(command, SessionCommand::Concede(_)))
            .count()
    };
    let mut client = in_game();
    click(&mut client, Role::Button, "Settings");
    click(&mut client, Role::Button, "Concede");
    // A first press, perhaps a slip, only asks.
    assert_eq!(concessions(&mut client), 0);
    let names = controls(&mut client);
    assert!(names.contains(&"Confirm Concede".to_owned()), "{names:?}");

    // Closing the sheet puts the confirmation back.
    client.dispatch(&Action::new(SettingsMessage::Close));
    click(&mut client, Role::Button, "Settings");
    let names = controls(&mut client);
    assert!(names.contains(&"Concede".to_owned()), "{names:?}");

    click(&mut client, Role::Button, "Concede");
    click(&mut client, Role::Button, "Confirm Concede");
    assert_eq!(concessions(&mut client), 1);
    assert!(
        !controls(&mut client).contains(&"Gameplay".to_owned()),
        "the sheet closed"
    );
}

#[test]
fn concede_is_absent_on_the_start_screen() {
    let mut client = in_game();
    client.dispatch(&Action::new(app_screens::screens::start::Message::Open(
        Screen::Start,
    )));
    client.dispatch(&Action::new(SettingsMessage::Open));
    let names = controls(&mut client);
    assert!(names.contains(&"Auto Tap".to_owned()), "{names:?}");
    assert!(!names.contains(&"Concede".to_owned()), "{names:?}");
}

#[test]
fn escape_closes_the_sheet() {
    let mut client = in_game();
    click(&mut client, Role::Button, "Settings");
    assert!(controls(&mut client).contains(&"Gameplay".to_owned()));
    client.handle(Input::Device(DeviceInput::Key(Key {
        code: KeyCode::Escape,
        phase: KeyPhase::Down,
        modifiers: Modifiers::default(),
    })));
    assert!(!controls(&mut client).contains(&"Gameplay".to_owned()));
}

/// The settings the client last asked to save, if it asked.
fn saved(client: &mut Client) -> Option<app_client::settings::Settings> {
    std::iter::from_fn(|| client.next_request())
        .filter_map(|request| match request {
            Request::SaveSettings(settings) => Some(settings),
            _ => None,
        })
        .last()
}

#[test]
fn the_graphics_row_shows_the_saved_value() {
    use app_client::settings::{Graphics, Setting};
    let mut client = in_game();
    client.dispatch(&Action::new(SettingsMessage::Change(Setting::Graphics(
        Graphics::Enhanced,
    ))));
    client.dispatch(&Action::new(SettingsMessage::Open));
    client.dispatch(&Action::new(SettingsMessage::Tab(Tab::Graphics)));
    let frame = client.frame(1);
    let selected = |name: &str| {
        frame.resolved[find(frame, Role::Button, &format!("Quality Level: {name}"))]
            .state
            .has(StateBits::SELECTED)
    };
    assert!(selected("Enhanced"));
    assert!(!selected("Automatic"));
    assert!(!selected("Baseline"));
}

#[test]
fn choosing_baseline_saves_it() {
    use app_client::settings::Graphics;
    let mut client = in_game();
    click(&mut client, Role::Button, "Settings");
    click(&mut client, Role::Button, "Graphics");
    click(&mut client, Role::Button, "Quality Level: Baseline");
    let settings = saved(&mut client).expect("a save");
    assert_eq!(settings.graphics, Graphics::Baseline);
}

#[test]
fn a_renderer_without_enhanced_disables_the_choice() {
    let mut client = in_game();
    client.set_enhanced_available(false);
    click(&mut client, Role::Button, "Settings");
    click(&mut client, Role::Button, "Graphics");
    let frame = client.frame(1);
    assert!(
        frame.resolved[find(frame, Role::Button, "Quality Level: Enhanced")]
            .state
            .has(StateBits::DISABLED)
    );
    find(frame, Role::Text, "Enhanced unavailable");
    click(&mut client, Role::Button, "Quality Level: Enhanced");
    assert!(saved(&mut client).is_none());
    click(&mut client, Role::Button, "Quality Level: Baseline");
    assert_eq!(
        saved(&mut client).unwrap().graphics,
        app_client::settings::Graphics::Baseline,
    );
}

#[test]
fn the_fps_setting_shows_a_passive_readout_and_saves_both_states() {
    let mut client = in_game();
    let monitor = |client: &mut Client| {
        let frame = client.frame(1);
        frame.resolved.iter().find_map(|element| {
            (element.role == Role::Region && frame.name(element.name) == "FPS monitor")
                .then_some(element.state)
        })
    };
    assert!(monitor(&mut client).is_none());
    click(&mut client, Role::Button, "Settings");
    click(&mut client, Role::Button, "Graphics");
    click(&mut client, Role::Toggle, "FPS monitor");
    assert!(saved(&mut client).expect("settings saved").fps_monitor);

    client.set_frame_rates(app_client::FrameRates {
        current: Some(118),
        low: Some(60),
        target: Some(120),
        cadence: Some(120),
    });
    assert!(monitor(&mut client).unwrap().has(StateBits::PASSES));
    let frame = client.frame(1);
    for label in ["118", "1 min low", "60", "120 target", "120 Hz link"] {
        let text = &frame.resolved[find(frame, Role::Text, label)];
        assert!(text.state.has(StateBits::PASSES));
    }

    click(&mut client, Role::Button, "close");
    let frame = client.frame(1);
    let (left, _, _, _) = edges(frame, find(frame, Role::Region, "FPS monitor"));
    let (_, _, log_right, _) = edges(frame, find(frame, Role::Button, "Show log"));
    assert!(log_right < left);

    click(&mut client, Role::Button, "Settings");
    click(&mut client, Role::Button, "Graphics");
    click(&mut client, Role::Toggle, "FPS monitor");
    assert!(!saved(&mut client).expect("settings saved").fps_monitor);
    assert!(monitor(&mut client).is_none());
}

#[test]
fn the_fps_monitor_names_the_tier_and_follows_a_drop() {
    use kit_ui::input::Tier;

    /// The tier words the FPS monitor's panel holds.
    fn shown(client: &mut Client) -> Vec<String> {
        let frame = client.frame(1);
        let (left, top, right, bottom) = edges(frame, find(frame, Role::Region, "FPS monitor"));
        frame
            .resolved
            .iter()
            .enumerate()
            .filter(|(_, element)| element.role == Role::Text)
            .filter(|(index, _)| {
                let (l, t, r, b) = edges(frame, *index);
                l >= left && r <= right && t >= top && b <= bottom
            })
            .map(|(_, element)| frame.name(element.name).to_owned())
            .filter(|name| name == "Enhanced" || name == "Baseline")
            .collect()
    }

    let mut client = in_game();
    click(&mut client, Role::Button, "Settings");
    click(&mut client, Role::Button, "Graphics");
    click(&mut client, Role::Toggle, "FPS monitor");
    click(&mut client, Role::Button, "close");
    client.set_frame_rates(app_client::FrameRates {
        current: Some(118),
        low: Some(60),
        target: Some(120),
        cadence: Some(120),
    });
    client.handle(Input::Device(DeviceInput::Tier(Tier::Enhanced)));
    assert_eq!(shown(&mut client), ["Enhanced"]);
    // The rate rule drops the tier during play.
    client.handle(Input::Device(DeviceInput::Tier(Tier::Baseline)));
    assert_eq!(shown(&mut client), ["Baseline"]);
}

#[test]
fn each_automatic_choice_is_sent_to_the_session_with_the_stops() {
    use app_client::command::SessionCommand;
    use app_client::settings::Setting;
    use vellum_protocol::StopsSetting;

    type Read = fn(&StopsSetting) -> bool;
    type Switch = (fn(bool) -> Setting, Read);
    let switches: [Switch; 3] = [
        (Setting::AutoTap, |stops| stops.auto_tap),
        (Setting::AutoOrder, |stops| stops.auto_order),
        (Setting::AutoReplacement, |stops| stops.auto_replacement),
    ];
    for (setting, read) in switches {
        let mut client = in_game();
        while client.next_command().is_some() {}
        for on in [false, true] {
            client.dispatch(&Action::new(SettingsMessage::Change(setting(on))));
            let sent: Vec<_> = std::iter::from_fn(|| client.next_command())
                .filter_map(|command| match command {
                    SessionCommand::SetStops(_, stops) => Some(stops),
                    _ => None,
                })
                .collect();
            assert_eq!(sent.len(), 1, "{:?}", setting(on));
            assert_eq!(read(&sent[0]), on, "{:?}", setting(on));
            assert_eq!(saved(&mut client).map(|s| read(&s.stops)), Some(on));
        }
    }
}

#[test]
fn a_key_that_changes_the_window_saves_the_new_mode() {
    use app_client::settings::WindowMode;
    let mut client = in_game();
    client.handle(Input::Device(DeviceInput::Fullscreen(false)));
    let settings = saved(&mut client).expect("a save");
    assert_eq!(settings.window_mode, WindowMode::Windowed);
    client.handle(Input::Device(DeviceInput::Fullscreen(true)));
    let settings = saved(&mut client).expect("a save");
    assert_eq!(settings.window_mode, WindowMode::Fullscreen);
    // A window already in the saved mode asks for no save.
    client.handle(Input::Device(DeviceInput::Fullscreen(true)));
    assert!(saved(&mut client).is_none());
}

#[test]
fn a_window_the_player_resized_is_saved_as_the_current_size() {
    use app_client::settings::WindowSize;
    let mut client = in_game();
    let resized = |width, height| Input::Device(DeviceInput::WindowSize { width, height });
    client.handle(resized(1333, 777));
    let settings = saved(&mut client).expect("a save");
    assert_eq!(settings.window_size, WindowSize::Custom(1333, 777));
    // The same size asks for no save, and a listed size is that choice, not a custom one.
    client.handle(resized(1333, 777));
    assert!(saved(&mut client).is_none());
    client.handle(resized(1600, 900));
    let settings = saved(&mut client).expect("a save");
    assert_eq!(settings.window_size, WindowSize::Hd900);
}

#[test]
fn choosing_font_scale_reflows_buttons_and_restores_from_saved_settings() {
    use app_client::settings::FontScale;

    let open_graphics = |client: &mut Client| {
        click(client, Role::Button, "Settings");
        click(client, Role::Button, "Graphics");
    };
    let width = |client: &mut Client| {
        let frame = client.frame(1);
        let (left, _, right, _) = edges(frame, find(frame, Role::Button, "Gameplay"));
        right - left
    };

    let mut live = in_game();
    open_graphics(&mut live);
    let normal = width(&mut live);
    click(&mut live, Role::Button, "Font Scale: 150%");
    let large = width(&mut live);
    assert!(large > normal + 8.0, "{large} vs {normal}");
    let settings = saved(&mut live).expect("font scale was saved");
    assert_eq!(settings.font_scale, FontScale::Percent150);

    let mut restored = in_game();
    restored.handle(Input::Settings(settings));
    open_graphics(&mut restored);
    assert!((width(&mut restored) - large).abs() < 0.01);

    click(&mut live, Role::Button, "Font Scale: 100%");
    assert!((width(&mut live) - normal).abs() < 0.01);
}

#[test]
fn the_back_button_closes_the_sheet_as_escape_does() {
    let mut client = in_game();
    click(&mut client, Role::Button, "Settings");
    assert!(controls(&mut client).contains(&"Gameplay".to_owned()));
    let mouse = |phase, button| {
        Input::Device(DeviceInput::Pointer(kit_ui::input::Pointer {
            id: 0,
            kind: kit_ui::input::PointerKind::Mouse,
            phase,
            position: glam::Vec2::new(10.0, 10.0),
            button,
            wheel: glam::Vec2::ZERO,
            modifiers: Modifiers::default(),
        }))
    };
    // Forward and a pinch reach the client and change nothing.
    client.handle(mouse(
        kit_ui::input::PointerPhase::Down,
        kit_ui::input::Button::Forward,
    ));
    client.handle(mouse(
        kit_ui::input::PointerPhase::Magnify,
        kit_ui::input::Button::None,
    ));
    assert!(controls(&mut client).contains(&"Gameplay".to_owned()));
    client.handle(mouse(
        kit_ui::input::PointerPhase::Down,
        kit_ui::input::Button::Back,
    ));
    assert!(!controls(&mut client).contains(&"Gameplay".to_owned()));
}
