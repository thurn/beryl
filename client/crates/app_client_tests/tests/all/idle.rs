//! The client's idle and safe-swap accessors (`Client::screen`, `Client::sheet_open`,
//! `Client::game_in_progress`, `Client::table_connected`) across start, game, lobby and
//! manual-table screens.

use app_client::{Client, Config, Input, Screen};
use glam::Vec2;
use kit_frame::frame::Role;
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{
    Button, Insets, Key, KeyCode, KeyPhase, Modifiers, Pointer, PointerKind, PointerPhase, Size,
};
use vellum_protocol::GameUpdate;
use vellum_protocol::protocol::{LinkState, LossReason, OutcomeView, Side, Status};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder, lobby, table};

/// A client on macOS in a 1600 by 900 window, initialized on the start screen.
fn client_on_start() -> Client {
    let mut client = Client::new(
        crate::test_data::data(),
        Config {
            elements: 2048,
            draws: 2048,
            name_bytes: 65_536,
        },
    );
    client.handle(Input::Device(DeviceInput::Platform { mac: true }));
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 1600.0,
            height: 900.0,
        },
        scale: 2.0,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Agents(Vec::new()));
    client
}

fn game_view(status: Status) -> GameUpdate {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let mut view = builder.build();
    view.status = status;
    GameUpdate {
        session: vellum_protocol::SessionId(1),
        view,
    }
}

fn table_update(link: LinkState) -> GameUpdate {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let mut view = builder.build();
    let mut shown = table(&view);
    shown.link = link;
    view.table = Some(shown);
    GameUpdate {
        session: vellum_protocol::SessionId(2),
        view,
    }
}

fn key(client: &mut Client, code: KeyCode, command: bool) {
    for phase in [KeyPhase::Down, KeyPhase::Up] {
        client.handle(Input::Device(DeviceInput::Key(Key {
            code,
            phase,
            modifiers: Modifiers {
                command,
                ..Modifiers::default()
            },
        })));
    }
}

fn click(client: &mut Client, now: u64, role: Role, name: &str) {
    let frame = client.frame(now).clone();
    let element = (frame.resolved.iter())
        .find(|element| element.role == role && frame.name(element.name) == name)
        .unwrap_or_else(|| panic!("no {role:?} named {name:?}"));
    let at = element.corners.iter().copied().sum::<Vec2>() / 4.0;
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        client.handle(Input::Device(DeviceInput::Pointer(Pointer {
            id: 0,
            kind: PointerKind::Mouse,
            phase,
            position: at,
            button: Button::Primary,
            wheel: Vec2::ZERO,
            modifiers: Modifiers::default(),
        })));
    }
}

#[test]
fn accessors_report_start_screen_and_sheets() {
    let mut client = client_on_start();
    client.frame(0);
    assert_eq!(client.screen(), Screen::Start);
    assert!(!client.sheet_open());
    assert!(!client.game_in_progress());
    assert!(!client.table_connected());

    // Opening the bug report sheet sets `sheet_open` without leaving the start screen.
    key(&mut client, KeyCode::B, true);
    client.frame(1_000_000);
    assert_eq!(client.screen(), Screen::Start);
    assert!(client.sheet_open());

    // Escape closes the sheet again.
    key(&mut client, KeyCode::Escape, false);
    client.frame(2_000_000);
    assert_eq!(client.screen(), Screen::Start);
    assert!(!client.sheet_open());
}

#[test]
fn accessors_report_game_in_progress_and_game_over() {
    let mut client = client_on_start();
    client.handle(Input::Update(Box::new(game_view(Status::Playing))));
    client.frame(0);
    assert_eq!(client.screen(), Screen::Game);
    assert!(!client.sheet_open());
    assert!(client.game_in_progress());
    assert!(!client.table_connected());

    client.handle(Input::Update(Box::new(game_view(Status::Over {
        outcome: OutcomeView::Win {
            winner: Side::YOU,
            reason: LossReason::Life,
            by: None,
        },
    }))));
    client.frame(1_000_000);
    assert_eq!(client.screen(), Screen::Game);
    assert!(!client.game_in_progress());
    assert!(!client.table_connected());
}

#[test]
fn accessors_report_lobby_and_connected_table() {
    let mut client = client_on_start();
    client.handle(Input::Update(Box::new(table_update(
        LinkState::Connected {
            direct: true,
            round_trip_ms: None,
        },
    ))));
    client.frame(0);
    assert_eq!(client.screen(), Screen::Table);
    assert!(!client.game_in_progress());
    assert!(client.table_connected());
    client.apply_handoff(&serde_json::json!({"screen":"start","menu":{"route":"about"}}));
    assert_eq!(client.screen(), Screen::Table);

    // Moving to the manual table's lobby changes the screen to `Screen::Lobby`.
    client.handle(Input::Lobby(Box::new(lobby(true))));
    client.frame(1_000_000);
    assert_eq!(client.screen(), Screen::Lobby);
    assert!(!client.game_in_progress());

    // Leaving the lobby returns to the start screen and clears `table_connected`.
    click(&mut client, 2_000_000, Role::Button, "Leave table");
    assert!(client.table_connected());
    client.frame(3_000_000);
    click(&mut client, 300_000_000, Role::Button, "Leave table");
    client.frame(301_000_000);
    assert_eq!(client.screen(), Screen::Start);
    assert!(!client.table_connected());

    // A table whose peer left is not connected.
    client.handle(Input::Update(Box::new(table_update(LinkState::Left))));
    client.frame(302_000_000);
    assert_eq!(client.screen(), Screen::Table);
    assert!(!client.table_connected());
}

#[test]
fn menu_dust_uses_display_ticks_and_freezes_across_suspension() {
    use app_client::driver::Duration;
    use kit_frame::frame::{Frame, Material, Wake};
    use kit_ui::input::{Lifecycle, Tier};

    let dust = |frame: &Frame| {
        frame
            .draws
            .iter()
            .copied()
            .filter(|draw| draw.material == Material::Panel as u8 && draw.params[0] < 4.0)
            .collect::<Vec<_>>()
    };
    for tier in [Tier::Baseline, Tier::Enhanced] {
        let mut page = super::amethyst::home();
        page.give_input(Input::Device(DeviceInput::Tier(tier)));
        page.still();
        assert_eq!(page.client_mut().wake(), Wake::Never);
        assert_eq!(page.client_mut().display_wake(), Wake::Now);
        let first = dust(page.frame());
        let expected = if tier == Tier::Enhanced {
            12..=24
        } else {
            1..=8
        };
        assert!(
            expected.contains(&first.len()),
            "found {} motes",
            first.len()
        );
        page.step(Duration::from_millis(4_000));
        let later = dust(page.frame());
        assert_ne!(first, later);
        let mut other = super::amethyst::home();
        other.give_input(Input::Device(DeviceInput::Tier(tier)));
        other.still();
        for _ in 0..40 {
            other.step(Duration::from_millis(100));
        }
        assert_eq!(later, dust(other.frame()));
        page.give_input(Input::Device(DeviceInput::Lifecycle(Lifecycle::Suspended)));
        page.still();
        assert_eq!(page.client_mut().display_wake(), Wake::Never);
        assert!(page.frame().menu_light.is_none() && dust(page.frame()).is_empty());
        page.step(Duration::from_millis(60_000));
        page.give_input(Input::Device(DeviceInput::Lifecycle(Lifecycle::Resumed)));
        assert_eq!(later, dust(page.frame()));
        page.give_input(Input::Update(Box::new(game_view(Status::Playing))));
        assert!(page.frame().menu_faces.is_empty());
        assert!(page.frame().menu_light.is_none());
    }
}

// A swap while Confirm is down loses its release. A swap inside an editor
// loses the selection, even though the string itself can be restored.
#[test]
fn only_an_unoccupied_menu_can_swap_while_the_particles_move() {
    use kit_ui::input::{KeyCode, PadButton, PadEvent};
    let mut page = super::amethyst::home();
    assert!(page.client_mut().ready_for_swap());
    page.pad(PadEvent::Down(PadButton::South));
    assert!(!page.client_mut().ready_for_swap());
    page.pad(PadEvent::Up(PadButton::South));
    page.still();
    assert!(page.client_mut().ready_for_swap());
    page.press("button \"Advanced\"");
    page.still();
    page.press("field \"seed\"");
    assert!(!page.client_mut().ready_for_swap());
    page.key(KeyCode::Escape);
    page.still();
    assert!(page.client_mut().ready_for_swap());
}

// The installed session announces a resumed game before its first board.
// The agent list can arrive in the gap and the host can draw that frame.
#[test]
fn an_announced_resume_never_shows_home_while_waiting_for_the_board() {
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.handle(Input::GameStarted {
        session: vellum_protocol::SessionId(1),
        game: None,
        resumed: true,
    });
    client.handle(Input::Agents(Vec::new()));
    client.apply_handoff(&serde_json::json!({"screen":"start","menu":{"route":"single-player"}}));
    assert_eq!(client.screen(), Screen::Game);
    assert!(!client.ready_for_swap());
    let frame = client.frame(0);
    assert!(frame.menu_faces.is_empty());
    assert!(
        !frame
            .resolved
            .iter()
            .any(|node| frame.name(node.name) == "start")
    );
    client.handle(Input::Update(Box::new(game_view(Status::Playing))));
    assert!(client.frame(1).menu_faces.is_empty());
    assert!(client.game_in_progress());
}

// The GPU tier can change between presses. Compare actual target positions
// and the surfaces handed to the renderer, including the scrolled-out rows
// which are still needed by the inspector and focus navigation.
#[test]
fn the_settings_viewport_limits_paint_and_preserves_targets_across_tiers() {
    use kit_ui::input::{Nav, Tier};

    let mut page = super::amethyst::home();
    page.press("button \"Settings\"");
    page.still();
    page.key(KeyCode::Tab);
    for _ in 0..3 {
        page.nav(Nav::Down);
    }
    page.still();
    assert_eq!(page.client_mut().handoff()["focus"], "Resolution");
    page.nav(Nav::Confirm);
    page.still();
    page.find("menuitem \"85%\"");
    let mut previous = None;
    for tier in [Tier::Baseline, Tier::Enhanced] {
        page.give_input(Input::Device(DeviceInput::Tier(tier)));
        page.still();
        let frame = page.frame();
        let targets = frame
            .resolved
            .iter()
            .filter(|item| item.interactive)
            .map(|item| (item.id, item.corners, item.clip))
            .collect::<Vec<_>>();
        assert!(!targets.is_empty());
        if let Some(expected) = previous.replace(targets.clone()) {
            assert_eq!(targets, expected);
        }
        let mut outside = 0;
        for item in &frame.resolved {
            let Some(clip) = item.clip else { continue };
            if item.corners.iter().all(|p| p.y <= clip.y)
                || item.corners.iter().all(|p| p.y >= clip.y + clip.height)
            {
                outside += 1;
                assert!(
                    !frame.menu_faces.iter().any(|face| face.id == item.id),
                    "a fully clipped {} still has a surface",
                    frame.name(item.name)
                );
            }
        }
        assert!(outside > 0, "the list must extend past the viewport");
    }
}
