//! The failure notice: `Input::Failure` shows one line at the top of the screen with the words
//! of its failure, `GameStopped` alone carries a `Resume` button that asks the session to resume
//! the game, a tap on it takes it away, and a refused command shows nothing.

use app_client::command::{Reply, SessionCommand};
use app_client::{Client, Config, Failure, Input};
use glam::Vec2;
use kit_frame::frame::{Frame, Role};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Button, Insets, Modifiers, Pointer, PointerKind, PointerPhase, Size};
use vellum_protocol::{SessionError, SessionId};

const NOTICE: &str = "failure notice";

/// A client in a 1600 by 900 window, on the start screen.
fn client_on_start() -> Client {
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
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

fn frame(client: &mut Client, now: u64) -> Frame {
    client.frame(now * 1_000_000_000).clone()
}

fn named<'a>(frame: &'a Frame, role: Role, name: &str) -> Option<&'a kit_frame::frame::Resolved> {
    (frame.resolved.iter()).find(|element| element.role == role && frame.name(element.name) == name)
}

fn reads(frame: &Frame, words: &str) -> bool {
    (frame.resolved.iter()).any(|element| frame.name(element.name) == words)
}

fn press(client: &mut Client, at: Vec2) {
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

fn middle(element: &kit_frame::frame::Resolved) -> Vec2 {
    element.corners.iter().copied().sum::<Vec2>() / 4.0
}

/// The `Resume` commands the client has queued. The start screen queues others of its own.
fn resumes(client: &mut Client) -> usize {
    std::iter::from_fn(|| client.next_command())
        .filter(|command| *command == SessionCommand::Resume)
        .count()
}

#[test]
fn each_failure_shows_its_words_and_only_a_stopped_game_offers_resume() {
    let words = [
        (Failure::GameStopped, "The game stopped.", true),
        (
            Failure::SaveNotRestored,
            "A saved game could not be restored.",
            false,
        ),
        (
            Failure::SaveFailed,
            "Could not save. Check disk space.",
            false,
        ),
        (Failure::SettingsReset, "Settings were reset.", false),
        (Failure::GameNotStarted, "The game could not start.", false),
    ];
    for (failure, text, resumes) in words {
        let mut client = client_on_start();
        assert!(named(&frame(&mut client, 1), Role::Region, NOTICE).is_none());
        client.handle(Input::Failure(failure));
        let shown = frame(&mut client, 2);
        assert!(
            named(&shown, Role::Region, NOTICE).is_some(),
            "{failure:?} shows the notice"
        );
        assert!(reads(&shown, text), "{failure:?} reads {text:?}");
        assert_eq!(
            named(&shown, Role::Button, "Resume").is_some(),
            resumes,
            "{failure:?} has a Resume button only when the game stopped"
        );
    }
}

#[test]
fn resume_asks_the_session_to_resume_and_dismisses_the_notice() {
    let mut client = client_on_start();
    client.handle(Input::Failure(Failure::GameStopped));
    let shown = frame(&mut client, 1);
    let resume = named(&shown, Role::Button, "Resume").expect("a Resume button");
    press(&mut client, middle(resume));
    assert_eq!(resumes(&mut client), 1);
    assert!(named(&frame(&mut client, 2), Role::Region, NOTICE).is_none());
}

#[test]
fn a_tap_on_the_panel_dismisses_it_without_resuming() {
    let mut client = client_on_start();
    client.handle(Input::Failure(Failure::GameStopped));
    let shown = frame(&mut client, 1);
    let notice = named(&shown, Role::Region, NOTICE).expect("the notice");
    // Just inside the middle of the panel's left edge, on its padding, away from its button
    // and its rounded corners.
    let left = Vec2::new(
        notice
            .corners
            .iter()
            .map(|corner| corner.x)
            .fold(f32::MAX, f32::min)
            + 3.0,
        middle(notice).y,
    );
    press(&mut client, left);
    assert_eq!(resumes(&mut client), 0);
    assert!(named(&frame(&mut client, 2), Role::Region, NOTICE).is_none());
}

#[test]
fn a_later_failure_replaces_the_notice() {
    let mut client = client_on_start();
    client.handle(Input::Failure(Failure::GameStopped));
    client.handle(Input::Failure(Failure::SaveFailed));
    let shown = frame(&mut client, 1);
    assert!(reads(&shown, "Could not save. Check disk space."));
    assert!(!reads(&shown, "The game stopped."));
    assert!(named(&shown, Role::Button, "Resume").is_none());
}

#[test]
fn a_refused_command_shows_no_notice() {
    let mut client = client_on_start();
    client.handle(Input::Reply(Reply::Done(Err(SessionError::NotDeciding))));
    assert!(named(&frame(&mut client, 1), Role::Region, NOTICE).is_none());
}

#[test]
fn game_stopped_shows_the_notice_and_resume_queues_resume_once() {
    let mut client = client_on_start();
    client.handle(Input::GameStopped(SessionId(1)));
    let shown = frame(&mut client, 1);
    assert!(named(&shown, Role::Region, NOTICE).is_some());
    assert!(reads(&shown, "The game stopped."));
    let resume = named(&shown, Role::Button, "Resume").expect("a Resume button");
    press(&mut client, middle(resume));
    assert_eq!(resumes(&mut client), 1);
    assert!(named(&frame(&mut client, 2), Role::Region, NOTICE).is_none());
}
