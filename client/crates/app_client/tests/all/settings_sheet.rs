//! The settings sheet (docs/beryl-3d.md, "The flat layer"): the gear that opens it, the music
//! slider that saves a level, concede only in a game, and Escape that closes it.

use app_client::Client;
use app_client::command::Request;
use app_screens::screens::settings::Message as SettingsMessage;
use kit_ui::element::Action;
use kit_ui::input::Input as DeviceInput;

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

fn click(client: &mut Client, role: Role, name: &str) {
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
    assert!(!controls(&mut client).contains(&"Music".to_owned()));
    click(&mut client, Role::Button, "Settings");
    let names = controls(&mut client);
    for name in [
        "Music",
        "Effects",
        "Mute",
        "Full control",
        "Concede",
        "close",
    ] {
        assert!(
            names.contains(&name.to_owned()),
            "{name} is missing: {names:?}"
        );
    }
}

#[test]
fn dragging_the_music_slider_saves_the_new_level() {
    let mut client = in_game();
    client.dispatch(&Action::new(SettingsMessage::Open));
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
        !controls(&mut client).contains(&"Music".to_owned()),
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
    assert!(names.contains(&"Music".to_owned()));
    assert!(!names.contains(&"Concede".to_owned()), "{names:?}");
}

#[test]
fn escape_closes_the_sheet() {
    let mut client = in_game();
    click(&mut client, Role::Button, "Settings");
    assert!(controls(&mut client).contains(&"Music".to_owned()));
    client.handle(Input::Device(DeviceInput::Key(Key {
        code: KeyCode::Escape,
        phase: KeyPhase::Down,
        modifiers: Modifiers::default(),
    })));
    assert!(!controls(&mut client).contains(&"Music".to_owned()));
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
    let frame = client.frame(1);
    let selected = |name: &str| {
        frame.resolved[find(frame, Role::Button, name)]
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
    click(&mut client, Role::Button, "Baseline");
    let settings = saved(&mut client).expect("a save");
    assert_eq!(settings.graphics, Graphics::Baseline);
}

#[test]
fn a_renderer_without_enhanced_disables_the_choice() {
    let mut client = in_game();
    client.set_enhanced_available(false);
    click(&mut client, Role::Button, "Settings");
    let frame = client.frame(1);
    assert!(
        frame.resolved[find(frame, Role::Button, "Enhanced")]
            .state
            .has(StateBits::DISABLED)
    );
    find(frame, Role::Text, "Enhanced unavailable");
    click(&mut client, Role::Button, "Enhanced");
    assert!(saved(&mut client).is_none());
    click(&mut client, Role::Button, "Baseline");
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
    use beryl_protocol::StopsSetting;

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
