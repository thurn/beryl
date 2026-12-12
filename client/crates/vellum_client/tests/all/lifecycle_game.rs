//! A suspended phone resumes both while an opponent's answer is held and while the player
//! has a decision open. The session releases one view at a time, independent of CPU speed.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};

use app_client::command::{Reply, SessionCommand};
use app_client::{Client, Config, Input, Screen};
use kit_frame::frame::Frame;
use kit_ui::input::{Input as DeviceInput, Insets, Lifecycle, Size};
use vellum_client::session::{self, Session};
use vellum_client::sync::SyncSession;
use vellum_host::{Class, Draw, Feed, FrameLoop, Inbox, Shown, Ticked, Ticks};
use vellum_protocol::GameUpdate;
use vellum_protocol::ipc::ChooseRequest;
use vellum_session::{CandidateIndex, Status};

struct HeldGame {
    game: SyncSession,
    release: Receiver<()>,
    inbox: Inbox,
    started: bool,
}

impl Session for HeldGame {
    fn run(&mut self, command: SessionCommand) -> Reply {
        if self.started {
            self.game.send(command);
        } else {
            assert!(matches!(command, SessionCommand::Resume));
            self.started = true;
        }
        for input in self.game.take() {
            if matches!(input, Input::Update(_)) {
                self.inbox.send(Input::Nudge);
                if self.release.recv().is_err() {
                    break;
                }
            }
            if !matches!(input, Input::Reply(_)) {
                self.inbox.send(input);
            }
        }
        Reply::Done(Ok(()))
    }
}

#[derive(Default)]
struct Seen {
    views: Vec<GameUpdate>,
    lifecycle: Vec<Lifecycle>,
    frames: usize,
}

struct TestFeed(Rc<RefCell<Seen>>);
impl Feed for TestFeed {
    fn input(&mut self, input: &Input) {
        match input {
            Input::Update(update) => self.0.borrow_mut().views.push((**update).clone()),
            Input::Device(DeviceInput::Lifecycle(event)) => {
                self.0.borrow_mut().lifecycle.push(*event);
            }
            _ => {}
        }
    }
    fn after(&mut self, client: &mut Client, _: &Ticked) {
        self.0.borrow_mut().frames += 1;
        while client.next_command().is_some() {}
    }
}

struct TestTicks;
impl Ticks for TestTicks {
    fn set_running(&mut self, _: bool) {}
}
struct TestDraw;
impl Draw for TestDraw {
    fn draw(&mut self, _: &Frame) -> Option<Shown> {
        Some(Shown::default())
    }
}

fn tick(frames: &mut FrameLoop<TestTicks>, now: &mut u64) {
    *now += 16_666_667;
    assert!(
        frames.tick(*now, &mut TestDraw).is_some(),
        "the frame loop stopped"
    );
}

fn suspend_and_resume(frames: &mut FrameLoop<TestTicks>, now: &mut u64) {
    for event in [Lifecycle::Suspended, Lifecycle::Resumed] {
        frames.handle(Input::Device(DeviceInput::Lifecycle(event)));
        tick(frames, now);
    }
    // A replay cannot suspend the host while a live decision is pending.
    assert_eq!(frames.client().screen(), Screen::Game);
}

fn frame_loop() -> (FrameLoop<TestTicks>, Rc<RefCell<Seen>>) {
    let seen = Rc::new(RefCell::new(Seen::default()));
    let mut frames = FrameLoop::new(
        Client::new(crate::test_data::data(), Config::LARGEST),
        TestTicks,
    )
    .with_feed(Box::new(TestFeed(Rc::clone(&seen))));
    frames.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 852.0,
            height: 393.0,
        },
        scale: 3.0,
        safe_area: Insets::default(),
    }));
    (frames, seen)
}

#[test]
fn suspend_and_resume_during_opponent_and_player_decisions_play_to_game_over() {
    let (release, held) = channel();
    let (sent, inbox) = channel();
    let mut held = Some(held);
    let commands = session::spawn(
        Class::Utility,
        {
            let sender = sent.clone();
            move || HeldGame {
                game: SyncSession::new(vellum_protocol::RANDOM_DECK, "random", 11).unwrap(),
                release: held.take().unwrap(),
                inbox: Inbox::new(sender.clone(), || true),
                started: false,
            }
        },
        Inbox::new(sent, || true),
    );
    // Drop the release sender before joining the session if an assertion fails.
    let release = release;
    let (mut frames, seen) = frame_loop();
    let mut now = 0;
    let mut expected = Vec::new();
    let mut player_suspended = false;
    let mut opponent_suspended = false;
    let mut next = SessionCommand::Resume;
    for _ in 0..10_000 {
        commands.send(next);
        let mut decision = None;
        let mut over = false;
        let mut thinking = false;
        loop {
            let input = inbox.recv().expect("the session sends its views and reply");
            if matches!(input, Input::Nudge) {
                if thinking && !opponent_suspended {
                    suspend_and_resume(&mut frames, &mut now);
                    opponent_suspended = true;
                }
                release.send(()).unwrap();
                continue;
            }
            if let Input::Update(update) = &input {
                expected.push((**update).clone());
                match &update.view.status {
                    Status::Deciding { decision: d } => decision = Some(d.clone()),
                    Status::Over { .. } => over = true,
                    _ => {}
                }
                thinking = matches!(update.view.status, Status::Thinking);
            }
            let replied = matches!(input, Input::Reply(_));
            frames.handle(input);
            tick(&mut frames, &mut now);
            if replied {
                break;
            }
        }
        if over {
            break;
        }
        let decision = decision.expect("the game reaches a player decision or game over");
        if !player_suspended {
            suspend_and_resume(&mut frames, &mut now);
            player_suspended = true;
        }
        let count = decision.candidates.len() as u32;
        let index = ((decision.id.seq * 7 + 3) % count) as u16;
        next = SessionCommand::Choose(ChooseRequest {
            decision: decision.id,
            index: CandidateIndex(index),
            continuation: None,
        });
    }
    commands.close();
    let seen = seen.borrow();
    assert!(player_suspended && opponent_suspended);
    assert_eq!(
        seen.lifecycle,
        [
            Lifecycle::Suspended,
            Lifecycle::Resumed,
            Lifecycle::Suspended,
            Lifecycle::Resumed
        ]
    );
    assert_eq!(
        seen.views, expected,
        "the feed received every view in order"
    );
    assert!(seen.frames >= seen.views.len() + 4);
    assert!(
        matches!(
            seen.views.last().map(|view| &view.view.status),
            Some(Status::Over { .. })
        ),
        "the game did not end"
    );
}
