//! A game whose thread panics: the client shows the "The game stopped." notice with Resume, and
//! pressing Resume resumes the game from its saved file.

use std::sync::mpsc::channel;
use std::time::Duration;

use app_client::command::{Reply, SessionCommand};
use app_client::{Client, Config, Input};
use glam::Vec2;
use kit_frame::frame::Role;
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Button, Insets, Modifiers, Pointer, PointerKind, PointerPhase, Size};
use vellum_client::session;
use vellum_host::{Class, Inbox};
use vellum_protocol::Status;

/// A limit that only a hung session reaches, far beyond any machine's time for this game.
const HANG: Duration = Duration::from_secs(120);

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

fn find_resume_button(client: &mut Client, now: u64) -> Vec2 {
    let shown = client.frame(now);
    assert!(
        shown.resolved.iter().any(|element| {
            element.role == Role::Region && shown.name(element.name) == "failure notice"
        }),
        "the failure notice appears after GameStopped"
    );
    assert!(
        shown
            .resolved
            .iter()
            .any(|element| shown.name(element.name) == "The game stopped."),
        "the notice reads 'The game stopped.'"
    );
    let resume = shown
        .resolved
        .iter()
        .find(|element| element.role == Role::Button && shown.name(element.name) == "Resume")
        .expect("the notice carries a Resume button");
    resume.corners.iter().copied().sum::<Vec2>() / 4.0
}

#[test]
fn a_game_thread_panic_shows_the_notice_and_resume_restores_from_save() {
    let scratch = tempfile::tempdir().unwrap();
    let dirs = vellum_shell::Dirs {
        data: scratch.path().to_path_buf(),
        logs: scratch.path().join("logs"),
        bugs: scratch.path().join("bugs"),
    };

    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 1600.0,
            height: 900.0,
        },
        scale: 2.0,
        safe_area: Insets::default(),
    }));

    let (sender, inbox) = channel();
    let mut armed = false;
    let commands = session::spawn(
        Class::Utility,
        {
            let inbox = Inbox::new(sender.clone(), || true);
            let dirs = dirs.clone();
            move || {
                if !armed {
                    armed = true;
                    vellum_session::fault::panic_in_next_decision();
                }
                session::Live::new(Some(dirs.clone()), inbox.clone())
                    .played_by("random", "random", vellum_protocol::DECKS[0].key, 0xFA_0001)
                    .expect("validated deck")
            }
        },
        Inbox::new(sender, || true),
    );

    let dead_session = loop {
        let input = inbox
            .recv_timeout(HANG)
            .expect("the session reports the stopped game within the hang limit");
        let stopped = match input {
            Input::GameStopped(session) => Some(session),
            _ => None,
        };
        client.handle(input);
        if let Some(session) = stopped {
            break session;
        }
    };

    // Drain any commands queued before the notice, then check the notice and press Resume.
    while client.next_command().is_some() {}

    let resume_at = find_resume_button(&mut client, 1_000_000_000);

    press(&mut client, resume_at);
    let mut resumes = 0;
    while let Some(command) = client.next_command() {
        if command == SessionCommand::Resume {
            resumes += 1;
        }
        commands.send(command);
    }
    assert_eq!(resumes, 1, "pressing Resume queues SessionCommand::Resume");

    let (mut replied, mut resumed_deciding) = (false, false);
    while !(replied && resumed_deciding) {
        let input = inbox
            .recv_timeout(HANG)
            .expect("the resumed game emits a decision within the hang limit");
        match &input {
            Input::Reply(Reply::Done(Ok(()))) => replied = true,
            Input::Update(update)
                if update.session != dead_session
                    && matches!(update.view.status, Status::Deciding { .. }) =>
            {
                resumed_deciding = true;
            }
            Input::Failure(failure) => panic!("unexpected failure during resume: {failure:?}"),
            Input::GameStopped(session) => {
                panic!("resumed game stopped again: {session:?}")
            }
            _ => {}
        }
        client.handle(input);
    }

    let after = client.frame(2_000_000_000);
    assert!(
        !after.resolved.iter().any(|element| {
            element.role == Role::Region && after.name(element.name) == "failure notice"
        }),
        "pressing Resume dismissed the failure notice"
    );

    commands.close();
}
