//! A game played through `SyncSession` is a function of its seed and the client's inputs: the
//! same seeded game, answered by pressing the orange button whenever the client shows a
//! decision, plays to the same end twice. A decision whose orange button is off, such as the
//! discard to hand size, is answered by clicking the first card it marks as eligible.

use app_client::command::{Reply, SessionCommand};
use app_client::{Client, Config, Input};
use glam::Vec2;
use kit_frame::frame::Role;
use kit_ui::input::{
    Button, Input as DeviceInput, Insets, Modifiers, Nav, NavEvent, NavPhase, Pointer, PointerKind,
    PointerPhase, Size,
};
use vellum_client::session::Session;
use vellum_client::sync::SyncSession;
use vellum_protocol::ipc::ChooseRequest;
use vellum_protocol::protocol::{DecisionId, PlayerView, Status};
use vellum_protocol::script::{Mark, Subject};
use vellum_session::CandidateIndex;

/// The ticks a decision may stay open, with the orange button pressed on each, before the
/// first card it marks as eligible is clicked.
const PATIENCE: u32 = 60;

#[test]
fn progress_follows_commands_and_clears_when_the_session_ends() {
    let deck = vellum_protocol::DECKS[0].key;
    let mut session = SyncSession::new(deck, "greedy", 7).expect("the deck is known");
    let before = session.progress().expect("the game is in progress");
    let decision = session
        .take()
        .into_iter()
        .rev()
        .find_map(|input| match input {
            Input::Update(update) => match &update.view.status {
                Status::Deciding { decision } => Some(decision.id),
                _ => None,
            },
            _ => None,
        })
        .expect("the game starts with a decision");
    assert_eq!(session.progress(), Some(before));
    let reply = session.run(SessionCommand::Choose(ChooseRequest {
        decision,
        index: CandidateIndex(0),
        continuation: None,
    }));
    assert!(matches!(
        reply,
        Reply::DecisionAction { result: Ok(()), .. }
    ));
    let after = session.progress().expect("the game is still in progress");
    assert!(after.decisions > before.decisions);
    session.end();
    assert_eq!(session.progress(), None);
}

/// Clicks the middle of the card in `slot`, if the client draws it.
fn click_card(client: &mut Client, now: u64, slot: u16) {
    let frame = client.frame(now);
    let Some(element) = frame
        .resolved
        .iter()
        .find(|element| element.role == Role::Card && element.id.0 == u32::from(slot))
    else {
        return;
    };
    let [a, _, c, _] = element.corners;
    let position = a.midpoint(c);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        client.handle(Input::Device(DeviceInput::Pointer(Pointer {
            id: 1,
            kind: PointerKind::Touch,
            phase,
            position,
            button: Button::Primary,
            wheel: Vec2::ZERO,
            modifiers: Modifiers::default(),
        })));
    }
}

/// The ticks a game may take: far more than a game answered by passing needs, so that only a
/// hang reaches it.
const TICKS: u32 = 200_000;

/// The length of a tick: 60 frames a second, in nanoseconds.
const TICK: u64 = 16_666_667;

/// Plays the game of `deck` against the greedy agent dealt from `seed`, pressing the orange
/// button on every tick at which the latest view asks the human to decide, and returns the
/// view of the game's end.
fn play(deck: &str, seed: u64) -> PlayerView {
    let mut session = SyncSession::new(deck, "greedy", seed).expect("the deck is known");
    let mut client = Client::new(
        crate::test_data::data(),
        Config {
            elements: 2048,
            draws: 4096,
            name_bytes: 65_536,
        },
    );
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 1280.0,
            height: 800.0,
        },
        scale: 2.0,
        safe_area: Insets::default(),
    }));
    let mut latest: Option<PlayerView> = None;
    // The decision open, and for how many ticks it has been.
    let mut open: Option<(DecisionId, u32)> = None;
    let mut now = 0;
    for tick in 0..TICKS {
        for input in session.take() {
            if let Input::Update(update) = &input {
                latest = Some(update.view.clone());
            }
            client.handle(input);
        }
        if let Some(view) = &latest {
            match view.status {
                Status::Over { .. } => {
                    session.end();
                    return view.clone();
                }
                Status::Deciding { ref decision } => {
                    let waited = match open {
                        Some((id, waited)) if id == decision.id => waited + 1,
                        _ => 0,
                    };
                    open = Some((decision.id, waited));
                    let eligible = decision.prompt.marks.iter().rev().find_map(|marked| {
                        match (&marked.on, &marked.mark) {
                            (Subject::Object { slot }, Mark::Eligible) => Some(slot.0),
                            _ => None,
                        }
                    });
                    match eligible {
                        Some(slot) if waited % PATIENCE == PATIENCE - 1 => {
                            click_card(&mut client, now, slot);
                        }
                        _ => client.handle(Input::Device(DeviceInput::Nav(NavEvent {
                            action: Nav::Primary,
                            phase: NavPhase::Down,
                        }))),
                    }
                }
                _ => {}
            }
        }
        now += TICK;
        client.frame(now);
        while let Some(command) = client.next_command() {
            session.send(command);
        }
        if tick % 10_000 == 9_999 {
            let progress = session.progress();
            let turn = latest.as_ref().map(|view| view.turn.number);
            eprintln!("tick {tick}: turn {turn:?}, {progress:?}");
        }
    }
    panic!(
        "the game of {deck} from seed {seed} did not end in {TICKS} ticks; it stands at {:?}",
        latest.map(|view| (view.turn.number, view.status))
    );
}

#[test]
fn a_seeded_game_through_the_sync_session_ends_the_same_twice() {
    let deck = vellum_protocol::DECKS[0].key;
    let seed = 7;
    let first = play(deck, seed);
    // The client answered decisions through several turns, not only the opening hand.
    assert!(
        first.turn.number > 2,
        "the game of {deck} from seed {seed} ended on turn {}: {:?}",
        first.turn.number,
        first.status
    );
    let serialized = |view: &PlayerView| serde_json::to_string(view).expect("a view serializes");
    let second = play(deck, seed);
    assert!(
        serialized(&first) == serialized(&second),
        "the game of {deck} from seed {seed} ended differently the second time; rerun with \
         `just client cargo-test -p vellum_client sync::`"
    );
}
