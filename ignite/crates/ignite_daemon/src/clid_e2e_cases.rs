//! The end-to-end cases of CLI mode (see the parent module for the rig and the scripted
//! program).

use serde_json::json;

use super::*;
use Step::{Emit, Exit as ExitWith, Init, Result as Done, Say, Wait};

fn held() -> [Step; 4] {
    [Init, Wait, Say("done".to_owned()), Done]
}

fn codex_init(thread: &str) -> Step {
    Emit(json!({"type": "thread.started", "thread_id": thread}))
}

fn codex_message(text: &str) -> Step {
    Emit(json!({"type": "item.completed", "item": {"type": "agent_message", "text": text}}))
}

fn codex_done() -> Step {
    Emit(json!({"type": "turn.completed", "usage": {"input_tokens": 1, "output_tokens": 1}}))
}

#[test]
fn cli_e2e_a_configured_provider_runs_a_ticket_with_an_existing_dialect() {
    let rig = Rig::new("provider");
    let turn = [
        codex_init("fake-transcript"),
        codex_message("done"),
        codex_done(),
    ];
    rig.script(1, &turn);
    rig.script(2, &turn);

    assert!(!rig.daemon.offers("fake"));
    let adapter = &rig.daemon.app("fake").unwrap().app;
    rig.health.tick(&rig.ctx, &[("fake", adapter.as_ref())]);
    assert!(rig.daemon.offers("fake"));
    assert!(!rig.daemon.offers("claude"));

    let session = rig.begin_on("fake", "");
    assert!(session.as_str().starts_with("cli-fake-"));
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();

    assert_eq!(rig.ends(), [TurnEnd::Clean]);
    assert_eq!(&rig.args(2)[..4], ["exec", "--json", "-m", "fake-model"]);
    assert!(
        rig.prompt(2)
            .contains("ignite start T.1 --reservation c0de")
    );
    let slot = &rig.daemon.slots("fake")[0];
    assert_eq!(slot.transcript.as_deref(), Some("fake-transcript"));
    let (_, lines) = rig
        .daemon
        .session_digest(session.as_str())
        .unwrap()
        .unwrap();
    assert_eq!(lines[0].text, "done");
    assert_eq!(lines[1].text, "completed");
}

/// Every turn of `session` and how each ended, in order.
fn turns_of(rig: &Rig, session: &SessionId) -> Vec<(i64, String, Option<String>)> {
    let conn = Rig::open(&rig.home);
    store::turns(&conn, session.as_str())
        .unwrap()
        .into_iter()
        .map(|t| (t.turn, t.state, t.end_kind))
        .collect()
}

#[test]
fn cli_e2e_a_daemon_restart_during_a_turn_neither_starts_it_again_nor_ends_it_twice() {
    let mut rig = Rig::new("restart");
    rig.script(1, &held());
    rig.script(2, &held());
    let session = rig.begin();
    rig.wait_started(1);

    rig.restart();
    rig.daemon.recover().unwrap();
    rig.daemon.step().unwrap();
    assert_eq!(
        rig.invocations(),
        1,
        "the running turn was not started again"
    );
    assert_eq!(rig.slot().state, SlotState::Running);

    rig.open_gate(1);
    rig.wait_turn(&session, 1);
    rig.restart();
    rig.daemon.step().unwrap();
    rig.wait_started(2);
    rig.daemon.step().unwrap();
    assert_eq!(rig.ends(), vec![TurnEnd::Clean], "the end was applied once");
    assert_eq!(rig.invocations(), 2);
    assert_eq!(rig.prompt(2), block_text(&TicketId::new(TICKET).unwrap()));
    let turns = turns_of(&rig, &session);
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].1, "ended");
}

/// Parks the worker on its real gate handle and gives dispatch one chance to see it stuck.
fn stalled_gate(rig: &Rig, finish_on_release: bool) -> (SessionId, Handle) {
    use crate::dispatchd::{HeadlessDispatch, STUCK_COMMAND_S, Setup};

    let session = rig.begin();
    let database = Arc::new(Mutex::new(Rig::open(&rig.home)));
    let handles = Handles::open(rig.clock.clone(), database.clone()).unwrap();
    let handle = handles.create("check", Some(&session), None);
    *lock(&rig.host.gate) = Some(Gate {
        verb: "check",
        activity_visible: true,
        session: session.clone(),
        handle: handle.clone(),
        started: rig.clock.now(),
        handles,
        database,
        finish_on_release,
    });
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();
    assert_eq!(rig.slot().state, SlotState::WaitingVerb);

    let dispatch = HeadlessDispatch::new(
        Pool::new(Rig::open(&rig.home)),
        rig.host.clone(),
        Setup {
            os: ignite_core::config::Os::Macos,
            families: Vec::new(),
        },
    );
    dispatch.set_cli(rig.daemon.clone(), &rig.ctx.config);
    rig.clock.advance(STUCK_COMMAND_S);
    dispatch.tick(&rig.ctx);
    assert!(rig.releases().is_empty());
    rig.clock.advance(crate::dispatchd::IDLE_AFTER_MESSAGE_S);
    dispatch.tick(&rig.ctx);
    (session, handle)
}

#[test]
fn cli_e2e_a_stalled_gate_finishing_during_release_keeps_the_claim() {
    let mut rig = Rig::new("gate-finishes");
    let (session, handle) = stalled_gate(&rig, true);
    assert!(rig.releases().is_empty());
    assert_eq!(rig.host.holders()[&session].as_str(), TICKET);

    // Restart after the result is durable, as the verb process and the daemon can end
    // independently. The new daemon can read the result before it resumes the worker.
    let gate = lock(&rig.host.gate).take().unwrap();
    let handles = Handles::open(rig.clock.clone(), gate.database).unwrap();
    let waited = handles.wait(&handle, 0, Some(&session));
    assert!(matches!(waited, crate::handles::Waited::Done(reply) if reply.exit == Exit::Success));

    rig.restart();
    rig.daemon.step().unwrap();
    rig.wait_turn(&session, 2);
    let prompt = rig.prompt(2);
    assert_eq!(
        prompt,
        format!("`ignite check {handle}` finished (exit 0).\nCommand output:\n    the gate passed")
    );
    assert_eq!(rig.host.holders()[&session].as_str(), TICKET);
}

#[test]
fn cli_e2e_a_gate_that_stays_stuck_can_still_lose_its_claim() {
    let rig = Rig::new("gate-stays-stuck");
    let (session, _) = stalled_gate(&rig, false);
    assert!(!rig.host.holders().contains_key(&session));
    assert!(matches!(
        rig.releases().as_slice(),
        [(ReleaseCause::TakenBack, reason)] if reason.contains("command stuck")
    ));
    lock(&rig.host.gate).take();
    rig.daemon.step().unwrap();
    assert_eq!(rig.invocations(), 1);
    assert_eq!(rig.daemon.check(&session), SessionCheck::Gone);
}

#[test]
fn cli_e2e_a_program_killed_mid_turn_resumes_its_transcript_as_interrupted() {
    let rig = Rig::new("killed");
    rig.script(1, &[Init, Wait]);
    let session = rig.begin();
    rig.wait_started(1);
    find_run(&rig.home, &session, 1).unwrap().kill().unwrap();
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();
    rig.wait_turn(&session, 2);

    assert_eq!(rig.ends(), vec![TurnEnd::Interrupted]);
    assert_eq!(rig.invocations(), 2);
    let first = rig.args(1);
    let transcript = &first[first.iter().position(|a| a == "--session-id").unwrap() + 1];
    let second = rig.args(2);
    let resumed = second.iter().position(|a| a == "--resume").unwrap();
    assert_eq!(&second[resumed + 1], transcript);
    assert_eq!(rig.prompt(2), INTERRUPTED_TEXT);
}

#[test]
fn cli_e2e_a_reboot_that_left_no_supervisor_and_no_result_resumes_as_interrupted() {
    let mut rig = Rig::new("reboot");
    rig.script(1, &[Init, Wait]);
    let session = rig.begin();
    rig.wait_started(1);
    // A reboot can stop the supervisor before it records the turn's outcome.
    lock(&rig.supervisors)[0].kill_supervisor_for_test();
    rig.wait_turn(&session, 1);
    let run = find_run(&rig.home, &session, 1).unwrap();
    assert!(
        !run.dir().join("result.json").exists(),
        "the run wrote no result"
    );

    rig.restart();
    rig.daemon.recover().unwrap();
    rig.daemon.step().unwrap();
    rig.wait_turn(&session, 2);
    assert_eq!(rig.ends(), vec![TurnEnd::Interrupted]);
    assert_eq!(rig.invocations(), 2);
    assert!(rig.args(2).contains(&"--resume".to_owned()));
    assert_eq!(rig.prompt(2), INTERRUPTED_TEXT);
}

#[test]
fn cli_e2e_a_crash_between_recording_a_turn_and_starting_it_runs_it_once() {
    let mut rig = Rig::new("recorded");
    rig.restart_with(Arc::new(FailFirst {
        inner: rig.turns(),
        failed: AtomicBool::new(false),
    }));
    // The session exists once its turn is recorded, so the hand-off succeeds and the
    // daemon adds the session to the pool; the turn starts later.
    rig.try_begin().unwrap();
    assert_eq!(rig.invocations(), 0);
    let session = rig.slot().session.unwrap();
    assert_eq!(rig.slot().state, SlotState::Starting);

    rig.restart();
    assert_eq!(rig.daemon.recover().unwrap(), 1);
    rig.wait_turn(&session, 1);
    rig.daemon.recover().unwrap();
    assert_eq!(rig.invocations(), 1, "the recorded turn ran once");
    assert!(
        rig.prompt(1)
            .contains("ignite start T.1 --reservation c0de")
    );
}

#[test]
fn cli_e2e_recover_and_the_loop_starting_one_turn_at_once_run_it_once() {
    let mut rig = Rig::new("race");
    // The turn waits for its gate, so the loop cannot see it end and start the next one.
    rig.script(1, &held());
    rig.restart_with(Arc::new(FailFirst {
        inner: rig.turns(),
        failed: AtomicBool::new(false),
    }));
    let _ = rig.try_begin();
    let session = rig.slot().session.unwrap();
    lock(&rig.host.holders).insert(session.clone(), TicketId::new(TICKET).unwrap());

    rig.restart();
    std::thread::scope(|scope| {
        let daemon = &rig.daemon;
        let recovering = scope.spawn(move || daemon.recover());
        let stepping = scope.spawn(move || daemon.step());
        recovering.join().unwrap().unwrap();
        stepping.join().unwrap().unwrap();
    });
    rig.open_gate(1);
    rig.wait_turn(&session, 1);
    assert_eq!(rig.invocations(), 1, "one invocation of the program");
    rig.daemon.step().unwrap();
    assert_eq!(rig.ends(), vec![TurnEnd::Clean]);
}

#[test]
fn cli_e2e_a_row_an_older_build_wrote_is_read_and_continued() {
    let rig = Rig::new("older");
    // The columns of the first schema that had CLI slots, without any added since.
    let conn = Rig::open(&rig.home);
    conn.execute_batch(
        "INSERT INTO cli_slots (app, slot, session, ticket, state, turn, model) \
         VALUES ('claude', 1, 'cli-claude-0a1b2c3d', 'T.1', 'starting', 1, 'claude-test-1');
         INSERT INTO cli_turns (session, turn, app, slot, ticket, prompt) \
         VALUES ('cli-claude-0a1b2c3d', 1, 'claude', 1, 'T.1', 'Run the ticket.');",
    )
    .unwrap();
    let session = SessionId::new("cli-claude-0a1b2c3d").unwrap();
    lock(&rig.host.holders).insert(session.clone(), TicketId::new(TICKET).unwrap());

    assert_eq!(rig.daemon.recover().unwrap(), 1);
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();
    rig.wait_turn(&session, 2);
    assert_eq!(rig.prompt(1), "Run the ticket.");
    assert!(rig.args(1).contains(&"--session-id".to_owned()));
    assert_eq!(rig.ends(), vec![TurnEnd::Clean]);
    assert_eq!(rig.invocations(), 2, "the slot went on to its next turn");
    assert!(rig.args(2).contains(&"--resume".to_owned()));
}

#[test]
fn cli_e2e_a_plan_limit_releases_the_ticket_and_starts_the_usage_hold() {
    let rig = Rig::new("limit");
    let resets = START / 1000 + 3600;
    rig.script(
        1,
        &[
            Init,
            Emit(
                json!({"type": "rate_limit_event", "rate_limit_info": {"unifiedWindows": {
                    "five_hour": {"utilization": 1.0, "resetsAt": resets, "status": "rejected"}
                }}}),
            ),
            Emit(json!({
                "type": "result", "subtype": "error_during_execution",
                "is_error": true, "result": "You have hit your limit"
            })),
            ExitWith(1),
        ],
    );
    let session = rig.begin();
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();

    assert_eq!(
        rig.ends(),
        vec![TurnEnd::PlanLimit {
            window: Some("five_hour".to_owned())
        }]
    );
    let releases = rig.releases();
    assert_eq!(releases.len(), 1);
    let (cause, note) = &releases[0];
    assert_eq!(*cause, ReleaseCause::PlanLimit);
    assert!(note.contains("plan's limit"), "{note}");
    assert!(rig.daemon.slots("claude").is_empty());
    assert_eq!(rig.invocations(), 1);
    let pool = Pool::new(Rig::open(&rig.home));
    let rows = pool
        .with_database(|conn| ignite_store::local::plan_usage::latest(conn))
        .unwrap();
    assert_eq!(rows[0].provider, "claude");
    assert_eq!(rows[0].percent_used, Some(100.0));
}

#[test]
fn cli_e2e_a_refusal_holds_the_app_and_a_passing_probe_resumes_the_slot() {
    let rig = Rig::new("refusal");
    rig.script(
        1,
        &[
            Init,
            Emit(json!({
                "type": "result", "subtype": "error_during_execution",
                "is_error": true, "api_error_status": 404,
                "result": "There is an issue with the selected model"
            })),
            ExitWith(1),
        ],
    );
    let session = rig.begin();
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();

    assert!(matches!(
        rig.ends()[..],
        [TurnEnd::Hold {
            reason: HoldReason::ModelRefused,
            ..
        }]
    ));
    assert_eq!(rig.slot().state, SlotState::Parked);
    assert!(rig.releases().is_empty(), "a hold releases no ticket");
    assert!(rig.daemon.held("claude").is_some());
    rig.daemon.step().unwrap();
    assert_eq!(rig.invocations(), 1, "no turn starts during the hold");

    // The probe is due five minutes into the hold; it runs as invocation 2 and passes.
    rig.clock.advance(super::super::health::PROBE_EVERY_S + 1.0);
    let claude: &dyn CliApp = &Claude;
    rig.health.tick(&rig.ctx, &[("claude", claude)]);
    assert_eq!(rig.invocations(), 2);
    assert!(rig.args(2).contains(&MODEL.to_owned()));
    assert!(rig.daemon.held("claude").is_none());

    rig.hub.set_unreachable(true);
    assert!(matches!(rig.daemon.step(), Err(Error::Unreachable(_))));
    assert_eq!(rig.slot().state, SlotState::BackingOff);
    assert!(find_run(&rig.home, &session, 2).is_none());
    rig.hub.set_unreachable(false);

    rig.daemon.step().unwrap();
    rig.wait_turn(&session, 2);
    assert_eq!(rig.invocations(), 3, "the parked slot resumed");
    assert!(rig.args(3).contains(&"--resume".to_owned()));
    assert!(
        rig.prompt(3).contains("works again now"),
        "{}",
        rig.prompt(3)
    );
    assert!(rig.releases().is_empty());
}

#[test]
fn cli_e2e_a_passing_probe_retires_a_slot_reassigned_at_the_hub() {
    let rig = Rig::new("reassigned");
    rig.script(1, &[ExitWith(1)]);
    let session = rig.begin();
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();
    assert_eq!(rig.slot().state, SlotState::Parked);
    assert!(rig.daemon.held("claude").is_some());

    // The hub reassigned the ticket while the old worker's local tree still shows it leased.
    let new_holder = SessionId::new("cli-claude-replacement").unwrap();
    rig.set_hub_claim(&new_holder);
    assert_eq!(
        rig.host.holders().get(&session),
        Some(&TicketId::new(TICKET).unwrap())
    );
    rig.clock.advance(super::super::health::PROBE_EVERY_S + 1.0);
    rig.health.tick(&rig.ctx, &[("claude", &Claude)]);
    assert_eq!(rig.invocations(), 2);
    assert!(rig.daemon.held("claude").is_none());

    rig.daemon.step().unwrap();
    assert_eq!(rig.daemon.check(&session), SessionCheck::Gone);
    assert!(rig.daemon.slots("claude").is_empty());
    assert!(find_run(&rig.home, &session, 2).is_none());
    assert!(rig.releases().is_empty(), "the new holder keeps its claim");
}

#[test]
fn cli_e2e_a_restarted_daemon_rechecks_the_claim_before_launching_a_recorded_resume() {
    let mut rig = Rig::new("reassigned-after-recording");
    rig.script(1, &[ExitWith(1)]);
    let session = rig.begin();
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();
    assert_eq!(rig.slot().state, SlotState::Parked);

    rig.clock.advance(super::super::health::PROBE_EVERY_S + 1.0);
    rig.health.tick(&rig.ctx, &[("claude", &Claude)]);
    rig.restart_with(Arc::new(FailFirst {
        inner: rig.turns(),
        failed: AtomicBool::new(false),
    }));
    assert!(rig.daemon.step().is_err());
    assert_eq!(rig.slot().state, SlotState::Starting);

    rig.set_hub_claim(&SessionId::new("cli-claude-replacement").unwrap());
    rig.restart();
    rig.daemon.step().unwrap();
    assert!(rig.daemon.slots("claude").is_empty());
    assert!(find_run(&rig.home, &session, 2).is_none());
    assert_eq!(
        rig.daemon.turn_row(&session, 2).unwrap().unwrap().state,
        "ended"
    );
}

#[test]
fn cli_e2e_a_claim_released_for_silence_waits_for_the_heartbeat_and_continues_when_given_back() {
    let rig = Rig::new("released-for-silence");
    rig.script(1, &[ExitWith(1)]);
    let session = rig.begin();
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();
    assert_eq!(rig.slot().state, SlotState::Parked);

    // The machine was silent for two hours and the hub released the claim. The hold ends
    // before the heartbeat's reply arrives: the slot neither starts a turn nor retires.
    rig.set_hub_released(&session);
    rig.clock.advance(super::super::health::PROBE_EVERY_S + 1.0);
    rig.health.tick(&rig.ctx, &[("claude", &Claude)]);
    assert!(rig.daemon.held("claude").is_none());
    assert!(rig.daemon.step().is_err());
    assert_ne!(rig.daemon.check(&session), SessionCheck::Gone);
    assert_eq!(rig.invocations(), 2);

    // The heartbeat's reply says the hub gave the ticket back: the worker continues.
    rig.set_hub_claim(&session);
    rig.script(3, &[Init, Say("continuing".to_owned()), Done]);
    rig.daemon.step().unwrap();
    rig.wait_turn(&session, 2);
    assert_eq!(rig.invocations(), 3);
    assert!(rig.releases().is_empty());
}

#[test]
fn cli_e2e_a_worker_that_lost_its_ticket_while_away_ends_its_turn_and_frees_its_slot() {
    let rig = Rig::new("lost-while-away");
    rig.script(1, &held());
    let session = rig.begin();
    rig.wait_started(1);
    rig.daemon.step().unwrap();

    assert!(rig.daemon.retire(&session).unwrap());
    rig.wait_turn(&session, 1);
    assert_eq!(rig.daemon.check(&session), SessionCheck::Gone);
    assert!(rig.daemon.slots("claude").is_empty());
    let turn = rig.daemon.turn_row(&session, 1).unwrap().unwrap();
    assert_eq!(turn.state, "ended");
    rig.daemon.step().unwrap();
    assert_eq!(rig.invocations(), 1, "no turn starts after the retirement");
}

#[test]
fn cli_e2e_a_clean_end_holding_the_ticket_gets_the_block_text_once_then_releases() {
    let rig = Rig::new("block");
    rig.script(2, &[Init, Say("I stopped for the night".to_owned()), Done]);
    let session = rig.begin();
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();
    rig.wait_turn(&session, 2);
    assert_eq!(rig.invocations(), 2);
    assert_eq!(rig.prompt(2), block_text(&TicketId::new(TICKET).unwrap()));
    assert!(rig.releases().is_empty());

    rig.daemon.step().unwrap();
    let releases = rig.releases();
    assert_eq!(releases.len(), 1);
    let (cause, note) = &releases[0];
    assert_eq!(*cause, ReleaseCause::TakenBack);
    assert!(note.contains("I stopped for the night"), "{note}");
    assert!(rig.daemon.slots("claude").is_empty());
    assert_eq!(rig.invocations(), 2);
}

#[test]
fn cli_e2e_a_hand_off_begun_again_after_a_restart_starts_no_second_turn() {
    let mut rig = Rig::new("rebegin");
    rig.script(1, &held());
    let session = rig.begin();
    rig.wait_started(1);

    // The daemon saves a hand-off before `begin` and its new session after it, so a daemon
    // that died in between asks again for the same reservation.
    rig.restart();
    rig.daemon.recover().unwrap();
    let recovered = rig.daemon.begin_if(
        &rig.reservation("claude"),
        MODEL,
        Some("high"),
        None,
        false,
        &mut || panic!("a recorded start must skip new-worker admission"),
    );
    assert_eq!(recovered.unwrap(), Some(session.clone()));
    assert_eq!(rig.invocations(), 1, "no second turn started");
    assert_eq!(rig.daemon.slots("claude").len(), 1);

    rig.open_gate(1);
    rig.wait_turn(&session, 1);
    assert_eq!(turns_of(&rig, &session).len(), 1);
}

#[test]
fn cli_e2e_four_workers_on_two_providers_start_with_room_and_leave_at_landing() {
    use ignite_core::config::Os;
    use ignite_core::protocol::hub::Landed;
    use ignite_core::protocol::tickets::LandedWork;
    use ignite_core::traits::Hub;

    use crate::dispatchd::{HeadlessDispatch, Setup};

    let rig = Rig::new("worker-room");
    let fake_turn = [Init, Wait, Done, codex_init("fake-room"), codex_done()];
    probe_dispatch_providers(&rig);

    let headless_dispatch = HeadlessDispatch::new(
        Pool::new(Rig::open(&rig.home)),
        rig.host.clone(),
        Setup {
            os: Os::Macos,
            families: Vec::new(),
        },
    );
    headless_dispatch.set_cli(rig.daemon.clone(), &rig.ctx.config);
    for n in 1..=4 {
        queue_room_ticket(&rig, n);
        rig.script(n + 2, &fake_turn);
    }

    assert!(headless_dispatch.view().unwrap().is_empty());
    headless_dispatch.tick(&rig.ctx);
    let first_batch = headless_dispatch.view().unwrap();
    assert_eq!(first_batch.len(), 3);
    for worker in first_batch {
        lock(&rig.host.holders).insert(worker.session, worker.ticket.unwrap());
    }
    headless_dispatch.tick(&rig.ctx);
    for n in 3..=6 {
        rig.wait_started(n);
    }
    let workers = headless_dispatch.view().unwrap();
    assert_eq!(workers.len(), 4);
    for (app, tickets) in [("claude", ["T.1", "T.3"]), ("fake", ["T.2", "T.4"])] {
        let slots = rig.daemon.slots(app);
        assert_eq!(
            slots.iter().map(|slot| slot.index).collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(
            slots
                .iter()
                .map(|slot| slot.ticket.as_ref().unwrap().as_str())
                .collect::<Vec<_>>(),
            tickets,
        );
    }
    for worker in &workers {
        lock(&rig.host.holders).insert(worker.session.clone(), worker.ticket.clone().unwrap());
    }
    headless_dispatch.tick(&rig.ctx);
    assert!(
        headless_dispatch
            .view()
            .unwrap()
            .iter()
            .all(|worker| worker.state == "working")
    );

    for worker in &workers {
        rig.hub
            .landed(&Landed {
                ticket: worker.ticket.clone().unwrap(),
                machine: rig.ctx.machine.clone(),
                session: worker.session.clone(),
                work: LandedWork {
                    commits: vec!["abc1234".parse().unwrap()],
                    files: Vec::new(),
                    note: "Landed the test ticket.".to_owned(),
                    ..LandedWork::default()
                },
                fresh: false,
                pressure: None,
                defer_successor: false,
                test_only_files: Vec::new(),
                harness_files: Vec::new(),
                switch_on: Vec::new(),
                retire: Vec::new(),
                still_failing: Vec::new(),
                release: None,
            })
            .unwrap();
        lock(&rig.host.holders).remove(&worker.session);
    }
    for n in 3..=6 {
        rig.open_gate(n);
    }
    for worker in &workers {
        rig.wait_turn(&worker.session, 1);
    }
    rig.daemon.step().unwrap();
    headless_dispatch.tick(&rig.ctx);
    assert!(headless_dispatch.view().unwrap().is_empty());
    assert!(store::list(&Rig::open(&rig.home)).unwrap().is_empty());
}

fn probe_dispatch_providers(rig: &Rig) {
    rig.script(1, &[Init, Say("ready".to_owned()), Done]);
    rig.script(
        2,
        &[
            codex_init("fake-probe"),
            codex_message("ready"),
            codex_done(),
        ],
    );
    let fake = &rig.daemon.app("fake").unwrap().app;
    rig.health
        .tick(&rig.ctx, &[("claude", &Claude), ("fake", fake.as_ref())]);
    assert!(rig.daemon.offers("claude"));
    assert!(rig.daemon.offers("fake"));
}

fn queue_room_ticket(rig: &Rig, n: u32) {
    let provider = if n.is_multiple_of(2) {
        "fake"
    } else {
        "claude"
    };
    let ticket = TicketId::new(format!("T.{n}")).unwrap();
    let key = SessionId::new(format!("reservation-{n}")).unwrap();
    let detail = serde_json::from_value(serde_json::json!({
        "id": ticket, "next_child": 1, "title": "Test ticket", "type": "bug",
        "status": "open", "priority": 2, "created_at": rig.clock.now(),
        "created_by": "test", "updated_at": rig.clock.now(), "version": 1,
        "edges": [], "children": [], "ready": true, "blocked_by": [],
    }))
    .unwrap();
    rig.hub.insert_ticket(detail);
    rig.hub.queue_reservation(Reservation {
        master_blocker: false,
        provider: Some(provider.to_owned()),
        ticket,
        machine: rig.ctx.machine.clone(),
        session: key,
        expires_at: rig.clock.now().plus_seconds(600.0),
        code: format!("code-{n}"),
    });
}

#[test]
fn cli_e2e_two_repairs_resume_the_same_transcript_with_a_restart_between_them() {
    let mut rig = Rig::new("culprit-resume");
    let original = rig.begin();
    rig.wait_turn(&original, 1);
    lock(&rig.host.holders).remove(&original);
    rig.daemon.step().unwrap();
    assert_eq!(rig.daemon.check(&original), SessionCheck::Gone);

    let first = rig.args(1);
    let transcript = &first[first.iter().position(|arg| arg == "--session-id").unwrap() + 1];
    let start = |rig: &Rig, id: &str| {
        let ticket = TicketId::new(id).unwrap();
        let reservation = Reservation {
            master_blocker: false,
            provider: Some("claude".to_owned()),
            ticket: ticket.clone(),
            machine: rig.ctx.machine.clone(),
            session: SessionId::new("reservation-e2e").unwrap(),
            expires_at: rig.clock.now().plus_seconds(600.0),
            code: format!("code-{id}"),
        };
        let resume = Resume {
            culprit: Some(TicketId::new(TICKET).unwrap()),
            fresh_reason: None,
            prompt: format!("Repair {ticket}"),
        };
        rig.daemon
            .begin(&reservation, MODEL, Some("high"), Some(&resume), false)
    };

    rig.script(2, &held());
    let repair = start(&rig, "R.1").unwrap();
    rig.wait_started(2);
    rig.restart();
    rig.daemon.recover().unwrap();
    assert!(matches!(start(&rig, "R.2"), Err(Error::Conflict(reason)) if reason == CULPRIT_BUSY));
    rig.open_gate(2);
    rig.wait_turn(&repair, 1);
    rig.daemon.step().unwrap();

    let later = start(&rig, "R.2").unwrap();
    rig.wait_turn(&later, 1);
    for invocation in [2, 3] {
        assert!(
            rig.args(invocation)
                .windows(2)
                .any(|args| args == ["--resume", transcript])
        );
    }
}

#[test]
fn cli_e2e_tell_now_resumes_a_provider_that_prints_a_failed_result_when_ended() {
    let rig = Rig::new("tell-failed-result");
    let event =
        json!({"type": "result", "subtype": "error", "is_error": true, "result": "interrupted"});
    rig.script(1, &[Init, Step::OnTerminate { event, exit: 1 }, Wait]);
    let session = rig.begin();
    rig.wait_started(1);
    let order = "Urgent order about T.1, sent with `ignite tell --now`. Stop and land.";
    assert_eq!(
        rig.daemon.message(&session, order, true).unwrap(),
        messages::Delivery::TurnEnded
    );
    rig.wait_turn(&session, 1);
    #[cfg(unix)]
    {
        let log = find_run(&rig.home, &session, 1)
            .unwrap()
            .dir()
            .join("output.log");
        assert!(
            fs::read_to_string(log)
                .unwrap()
                .contains("\"result\":\"interrupted\"")
        );
    }
    rig.daemon.step().unwrap();
    rig.wait_turn(&session, 2);
    assert_eq!(rig.ends(), vec![TurnEnd::Interrupted]);
    assert_eq!(rig.invocations(), 2);
    assert!(rig.prompt(2).starts_with(order), "{}", rig.prompt(2));
}

/// Starts the ticket, ends its first turn and takes the ticket from the session, as a release
/// does, then begins the hub's next reservation of the ticket, which names that session. Returns
/// the session, the transcript of its first turn and the session the reservation started.
fn parked_and_offered_again(rig: &Rig) -> (SessionId, String, SessionId) {
    let parked = rig.begin();
    rig.wait_turn(&parked, 1);
    lock(&rig.host.holders).remove(&parked);
    rig.daemon.step().unwrap();
    assert_eq!(rig.daemon.check(&parked), SessionCheck::Gone);
    let first = rig.args(1);
    let transcript = first[first.iter().position(|arg| arg == "--session-id").unwrap() + 1].clone();
    let reservation = Reservation {
        session: parked.clone(),
        code: "c0de-2".to_owned(),
        ..rig.reservation("claude")
    };
    let continued = rig
        .daemon
        .begin(&reservation, MODEL, Some("high"), None, false)
        .unwrap();
    lock(&rig.host.holders).insert(continued.clone(), TicketId::new(TICKET).unwrap());
    rig.set_hub_claim(&continued);
    (parked, transcript, continued)
}

#[test]
fn cli_e2e_a_ticket_offered_again_continues_the_session_that_parked_it() {
    let rig = Rig::new("continue-parked");
    let (parked, transcript, continued) = parked_and_offered_again(&rig);
    assert_eq!(continued, parked);
    rig.wait_turn(&continued, 2);
    assert!(
        rig.args(2)
            .windows(2)
            .any(|args| args == ["--resume", transcript.as_str()])
    );
    assert!(rig.prompt(2).contains("--reservation c0de-2"));
}

/// The CLI may have pruned the transcript of a session the hub names again: its resumed first
/// turn fails, and the next turn starts a new transcript with the same hand-off prompt.
#[test]
fn cli_e2e_a_continued_session_whose_transcript_is_gone_starts_a_new_one() {
    let rig = Rig::new("continue-pruned");
    rig.script(2, &[Init, ExitWith(1)]);
    let (_, transcript, continued) = parked_and_offered_again(&rig);
    rig.wait_turn(&continued, 2);
    assert!(rig.args(2).contains(&transcript));
    rig.daemon.step().unwrap();
    rig.wait_turn(&continued, 3);
    assert!(
        !rig.args(3).contains(&"--resume".to_owned()),
        "{:?}",
        rig.args(3)
    );
    assert!(rig.prompt(3).contains("--reservation c0de-2"));
}
