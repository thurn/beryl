//! Match-time counting (`State::match_tenths`) and `prompt_answered` timing tests, driven by a
//! fake clock in the telemetry hooks.

use std::sync::Arc;
use std::time::Duration;

use app_client::Input;
use app_client::command::SessionCommand;
use app_client::settings::Settings;
use kit_frame::frame::{ElementId, Frame, NameRef, Place, Resolved, Role, StateBits};
use kit_ui::input::{
    Input as DeviceInput, Key, KeyCode, KeyPhase, Lifecycle, Modifiers, PadButton, PadEvent, Tier,
};
use vellum_client::app::telemetry::{Hooks, overlay_shown};
use vellum_host::Ticked;
use vellum_protocol::GameUpdate;
use vellum_protocol::ipc::ChooseRequest;
use vellum_protocol::prompt::{ButtonId, Click, ClickRequest, Purpose, ShapeBody};
use vellum_session::SessionId;
use vellum_session::protocol::{
    CandidateIndex, DecisionId, DecisionView, Kind as DecisionKind, OutcomeView, Status,
};
use vellum_telemetry::{Clock, FakeClock, State};

use super::telemetry::{data_dir, events_named, logs_on, unreachable};

fn view_update(session: SessionId, status: Status) -> Input {
    let mut view = vellum_protocol::testing::ViewBuilder::new().build();
    view.status = status;
    Input::Update(Box::new(GameUpdate { session, view }))
}

fn deciding_view(session: SessionId, seq: u32, purpose: Purpose) -> Input {
    let decision = DecisionView {
        id: DecisionId { session, seq },
        kind: DecisionKind::Priority,
        candidates: Vec::new(),
        resolving: None,
        prompt: Box::new(vellum_protocol::testing::prompt(
            purpose,
            "",
            Vec::new(),
            ShapeBody::Candidates,
        )),
        pass_to: None,
        pass_on: None,
        source: None,
        halt: false,
        cancellable: false,
        undo: 0,
        undo_depth: 0,
        refused: Vec::new(),
        acting_for: None,
        combos: Vec::new(),
    };
    view_update(session, Status::Deciding { decision })
}

fn dummy_tick() -> Ticked {
    Ticked {
        tick: 0,
        clock: 0,
        since_last: None,
        client: 0,
        shown: None,
        assets_idle: false,
        hz: 60.0,
        step: None,
    }
}

fn frame_with(name: &str) -> Frame {
    let mut frame = Frame::with_capacity(1, 0, name.len());
    frame.names.push_str(name);
    frame.resolved.push(Resolved {
        id: ElementId(1),
        parent: u32::MAX,
        role: Role::Region,
        name: NameRef {
            start: 0,
            len: u32::try_from(name.len()).unwrap(),
        },
        place: Place::Layer,
        pose: None,
        corners: [glam::Vec2::ZERO; 4],
        depth: 0.0,
        opacity: 1.0,
        clip: None,
        interactive: false,
        state: StateBits::default(),
        face: None,
        count: 0,
        annotations: [NameRef::default(); 2],
    });
    frame
}

#[test]
fn match_time_adds_tenths_and_survives_a_restart() {
    let data = data_dir("match-time-restart");
    let settings = logs_on();
    let clock = Arc::new(FakeClock::default());
    let mut hooks = Hooks::start_with_clock(
        data.0.clone(),
        Some(&settings),
        unreachable(),
        Arc::clone(&clock) as Arc<dyn Clock>,
    );

    // Time before the first view of a live game is not counted.
    clock.advance(Duration::from_secs(60));
    hooks.frame(Tier::Baseline, &dummy_tick());
    assert_eq!(hooks.telemetry().unwrap().match_tenths(), 0);

    // First view starts counting. After 30 seconds a frame tick saves state.json.
    hooks.input(&view_update(SessionId(1), Status::Thinking));
    clock.advance(Duration::from_secs(30));
    hooks.frame(Tier::Baseline, &dummy_tick());
    assert_eq!(State::load(&data.0).match_tenths, 5);

    // Two and a half more minutes bring the game to three minutes total (30 tenths).
    clock.advance(Duration::from_secs(150));
    hooks.input(&view_update(
        SessionId(1),
        Status::Over {
            outcome: OutcomeView::Draw,
        },
    ));
    assert_eq!(hooks.telemetry().unwrap().match_tenths(), 30);
    assert_eq!(State::load(&data.0).match_tenths, 30);

    // Time after Status::Over is not counted.
    clock.advance(Duration::from_secs(60));
    hooks.exiting();
    assert_eq!(State::load(&data.0).match_tenths, 30);

    // A restart loads the persisted count, and a resumed game counts from its resume.
    let clock2 = Arc::new(FakeClock::default());
    let mut restarted = Hooks::start_with_clock(
        data.0.clone(),
        Some(&settings),
        unreachable(),
        Arc::clone(&clock2) as Arc<dyn Clock>,
    );
    assert_eq!(restarted.telemetry().unwrap().match_tenths(), 30);
    clock2.advance(Duration::from_secs(60));
    restarted.input(&Input::GameStarted {
        session: SessionId(2),
        game: Some("resumed".to_owned()),
        resumed: true,
    });
    restarted.input(&view_update(SessionId(2), Status::Playing));
    clock2.advance(Duration::from_secs(60));
    restarted.exiting();
    assert_eq!(State::load(&data.0).match_tenths, 40);
}

#[test]
fn suspended_period_is_not_counted_toward_match_time() {
    let data = data_dir("match-time-suspended");
    let settings = logs_on();
    let clock = Arc::new(FakeClock::default());
    let mut hooks = Hooks::start_with_clock(
        data.0.clone(),
        Some(&settings),
        unreachable(),
        Arc::clone(&clock) as Arc<dyn Clock>,
    );

    hooks.input(&view_update(SessionId(1), Status::Thinking));
    clock.advance(Duration::from_secs(60));
    hooks.input(&Input::Device(DeviceInput::Lifecycle(Lifecycle::Suspended)));
    assert_eq!(State::load(&data.0).match_tenths, 10);

    // Five minutes while suspended are not counted.
    clock.advance(Duration::from_secs(300));
    hooks.input(&Input::Device(DeviceInput::Lifecycle(Lifecycle::Resumed)));
    clock.advance(Duration::from_secs(120));
    hooks.exiting();

    assert_eq!(hooks.telemetry().unwrap().match_tenths(), 30);
    assert_eq!(State::load(&data.0).match_tenths, 30);
}

#[test]
fn at_600_tenths_prompt_answered_is_dropped_and_game_finished_passes() {
    let data = data_dir("first-hour-cutoff");
    State {
        match_tenths: 590,
        ..State::default()
    }
    .save(&data.0)
    .unwrap();

    let settings = logs_on();
    let clock = Arc::new(FakeClock::default());
    let mut hooks = Hooks::start_with_clock(
        data.0.clone(),
        Some(&settings),
        unreachable(),
        Arc::clone(&clock) as Arc<dyn Clock>,
    );

    // First decision answered at 590 tenths: still under 600, so prompt_answered is sent.
    hooks.input(&deciding_view(SessionId(1), 1, Purpose::Mulligan));
    clock.advance(Duration::from_millis(1200));
    hooks.command(&SessionCommand::Choose(ChooseRequest {
        decision: DecisionId {
            session: SessionId(1),
            seq: 1,
        },
        index: CandidateIndex(0),
        continuation: None,
    }));

    // Advance one minute (10 tenths) so cumulative match time reaches 600 tenths.
    hooks.input(&deciding_view(SessionId(1), 2, Purpose::Priority));
    clock.advance(Duration::from_secs(60));
    hooks.command(&SessionCommand::PassOn(DecisionId {
        session: SessionId(1),
        seq: 2,
    }));
    assert_eq!(hooks.telemetry().unwrap().match_tenths(), 600);

    hooks.game_over(SessionId(1), &OutcomeView::Draw, 4, None, 0);

    let prompts = events_named(&hooks, "prompt_answered");
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0]["purpose"], "mulligan");
    assert_eq!(prompts[0]["answer_ms"], 1200);

    let finished = events_named(&hooks, "game_finished");
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["result"], "draw");
}

#[test]
fn prompt_answered_reports_purpose_interval_and_input_kind() {
    let data = data_dir("prompt-timing");
    let settings = logs_on();
    let clock = Arc::new(FakeClock::default());
    let mut hooks = Hooks::start_with_clock(
        data.0.clone(),
        Some(&settings),
        unreachable(),
        Arc::clone(&clock) as Arc<dyn Clock>,
    );

    // 1. Choose with default mouse input; a second view for the same decision id does not reset.
    let d1 = DecisionId {
        session: SessionId(1),
        seq: 1,
    };
    hooks.input(&deciding_view(SessionId(1), 1, Purpose::Target));
    clock.advance(Duration::from_millis(800));
    hooks.input(&deciding_view(SessionId(1), 1, Purpose::Target));
    clock.advance(Duration::from_millis(700));
    hooks.command(&SessionCommand::Choose(ChooseRequest {
        decision: d1,
        index: CandidateIndex(0),
        continuation: None,
    }));

    // 2. Click with keyboard input; a second click on the same decision id is not double-counted.
    let d2 = DecisionId {
        session: SessionId(1),
        seq: 2,
    };
    hooks.input(&Input::Device(DeviceInput::Key(Key {
        code: KeyCode::Space,
        phase: KeyPhase::Down,
        modifiers: Modifiers::default(),
    })));
    hooks.input(&deciding_view(SessionId(1), 2, Purpose::Attack));
    clock.advance(Duration::from_millis(2345));
    let confirm = SessionCommand::Click(ClickRequest {
        decision: d2,
        revision: 0,
        click: Click::Button {
            button: ButtonId::Confirm,
        },
    });
    hooks.command(&confirm);
    clock.advance(Duration::from_millis(500));
    hooks.command(&confirm);

    // 3. PassOn with controller input.
    let d3 = DecisionId {
        session: SessionId(1),
        seq: 3,
    };
    hooks.input(&Input::Device(DeviceInput::Pad(PadEvent::Down(
        PadButton::South,
    ))));
    hooks.input(&deciding_view(SessionId(1), 3, Purpose::Priority));
    clock.advance(Duration::from_millis(450));
    hooks.command(&SessionCommand::PassOn(d3));

    let prompts = events_named(&hooks, "prompt_answered");
    assert_eq!(prompts.len(), 3);
    assert_eq!(prompts[0]["purpose"], "target");
    assert_eq!(prompts[0]["answer_ms"], 1500);
    assert_eq!(prompts[0]["input_kind"], "mouse");
    assert_eq!(prompts[1]["purpose"], "attack");
    assert_eq!(prompts[1]["answer_ms"], 2345);
    assert_eq!(prompts[1]["input_kind"], "keyboard");
    assert_eq!(prompts[2]["purpose"], "priority");
    assert_eq!(prompts[2]["answer_ms"], 450);
    assert_eq!(prompts[2]["input_kind"], "controller");
}

#[test]
fn prompt_open_while_overlay_is_up_restarts_when_it_closes() {
    let data = data_dir("prompt-overlay");
    let settings = logs_on();
    let clock = Arc::new(FakeClock::default());
    let mut hooks = Hooks::start_with_clock(
        data.0.clone(),
        Some(&settings),
        unreachable(),
        Arc::clone(&clock) as Arc<dyn Clock>,
    );

    let d1 = DecisionId {
        session: SessionId(1),
        seq: 1,
    };
    hooks.input(&deciding_view(SessionId(1), 1, Purpose::Mulligan));
    clock.advance(Duration::from_secs(5));
    // Bug sheet or Analytics prompt opens, stays up for 40 seconds, then closes.
    hooks.set_overlay(true);
    clock.advance(Duration::from_secs(40));
    hooks.set_overlay(false);
    // Player answers 1.8 seconds after the overlay closes.
    clock.advance(Duration::from_millis(1800));
    hooks.command(&SessionCommand::Choose(ChooseRequest {
        decision: d1,
        index: CandidateIndex(0),
        continuation: None,
    }));

    let prompts = events_named(&hooks, "prompt_answered");
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0]["purpose"], "mulligan");
    assert_eq!(prompts[0]["answer_ms"], 1800);

    // Verify overlay_shown recognizes both sheet names in a Frame.
    let empty = Frame::with_capacity(0, 0, 0);
    assert!(!overlay_shown(&empty));
    assert!(overlay_shown(&frame_with("bug report")));
    assert!(overlay_shown(&frame_with("analytics")));
    assert!(!overlay_shown(&frame_with("settings")));
}

#[test]
fn match_time_and_prompt_answered_write_nothing_when_switches_are_off() {
    let data = data_dir("timing-off");
    let clock = Arc::new(FakeClock::default());
    let mut hooks = Hooks::start_with_clock(
        data.0.clone(),
        Some(&Settings::default()),
        unreachable(),
        Arc::clone(&clock) as Arc<dyn Clock>,
    );

    let d1 = DecisionId {
        session: SessionId(1),
        seq: 1,
    };
    hooks.input(&deciding_view(SessionId(1), 1, Purpose::Priority));
    clock.advance(Duration::from_secs(60));
    hooks.command(&SessionCommand::PassOn(d1));
    hooks.exiting();
    assert!(!data.0.join("telemetry").exists());
}
