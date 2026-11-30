//! A result can be ready before the worker ends the turn that detached it.

use std::sync::mpsc;

use ignite_core::protocol::client::Request;

use super::*;
use crate::server::{Registry, Server, Verb};
use crate::steps::Steps;

struct GatedTest(Mutex<mpsc::Receiver<()>>);

impl Verb for GatedTest {
    fn name(&self) -> &'static str {
        "test"
    }

    fn needs_the_tree_lease(&self) -> bool {
        false
    }

    fn run(&self, _ctx: &Context, _req: &Request) -> Reply {
        lock(&self.0).recv().unwrap();
        Reply::text(Exit::Success, "passed")
    }
}

fn server(rig: &Rig, registry: Registry) -> Server {
    Server::with_steps(
        rig.ctx.clone(),
        registry,
        Some(Arc::new(Mutex::new(Rig::open(&rig.home)))),
        Arc::new(Steps::new(rig.clock.clone())),
    )
    .unwrap()
}

fn request(rig: &Rig, session: &SessionId, verb: &str, args: Vec<String>, wait_s: u32) -> Request {
    Request {
        verb: verb.to_owned(),
        args,
        cwd: rig.home.clone(),
        session: Some(session.clone()),
        wait_s,
        pid: None,
    }
}

fn finish_detached_test(rig: &Rig, session: &SessionId) -> Handle {
    let (finish, gate) = mpsc::channel();
    let mut registry = Registry::default();
    registry.register(Box::new(GatedTest(Mutex::new(gate))));
    let server = server(rig, registry);
    let detached = server.handle(&request(rig, session, "test", Vec::new(), 0));
    assert_eq!(detached.exit, Exit::Running);
    let handle = detached.handle.unwrap();

    finish.send(()).unwrap();
    // Confirm the result is ready without collecting it on behalf of the worker.
    assert_eq!(
        server.handles().wait(&handle, 30, None),
        crate::handles::Waited::Done(Reply::text(Exit::Success, "passed"))
    );
    handle
}

fn collect(rig: &Rig, session: &SessionId, handle: &Handle) -> Reply {
    server(rig, Registry::default()).handle(&request(
        rig,
        session,
        "wait",
        vec![handle.to_string()],
        0,
    ))
}

fn warned_worker(rig: &Rig) -> SessionId {
    rig.script(1, &[Step::Init, Step::Say("idle".to_owned()), Step::Result]);
    rig.script(2, &[Step::Init, Step::Wait, Step::Result]);
    let session = rig.begin();
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();
    rig.wait_started(2);
    assert_eq!(rig.prompt(2), block_text(&TicketId::new(TICKET).unwrap()));
    session
}

fn end_second_turn(rig: &Rig, session: &SessionId) {
    rig.open_gate(2);
    rig.wait_turn(session, 2);
    rig.daemon.step().unwrap();
}

#[test]
fn cli_e2e_a_detached_test_finishing_before_turn_end_resumes_the_warned_worker() {
    let mut rig = Rig::new("result-before-end");
    rig.script(3, &[Step::Init, Step::Wait, Step::Result]);
    rig.script(4, &[Step::Init, Step::Wait, Step::Result]);
    let session = warned_worker(&rig);
    let handle = finish_detached_test(&rig, &session);
    rig.restart();
    end_second_turn(&rig, &session);
    rig.wait_started(3);

    assert_eq!(
        rig.prompt(3),
        format!("`ignite test {handle}` finished (exit 0).\nCommand output:\n    passed")
    );
    assert!(rig.releases().is_empty());
    assert_eq!(rig.host.holders()[&session].as_str(), TICKET);
    assert_eq!(collect(&rig, &session, &handle).exit, Exit::Success);

    rig.open_gate(3);
    rig.wait_turn(&session, 3);
    rig.daemon.step().unwrap();
    rig.wait_started(4);
    assert_eq!(rig.prompt(4), block_text(&TicketId::new(TICKET).unwrap()));
}

#[test]
fn cli_e2e_a_collected_result_does_not_prevent_release_after_the_warning() {
    let rig = Rig::new("collected-result");
    let session = warned_worker(&rig);
    let handle = finish_detached_test(&rig, &session);
    assert_eq!(collect(&rig, &session, &handle).exit, Exit::Success);

    end_second_turn(&rig, &session);
    assert!(matches!(
        rig.releases().as_slice(),
        [(ReleaseCause::TakenBack, note)] if note.contains("ended its turn twice")
    ));
    assert_eq!(rig.invocations(), 2);
    assert!(!rig.host.holders().contains_key(&session));
}

#[test]
fn cli_e2e_an_earlier_turns_uncollected_result_does_not_resume_the_worker_again() {
    let rig = Rig::new("old-result");
    for n in 1..=3 {
        rig.script(n, &[Step::Init, Step::Wait, Step::Result]);
    }
    let session = rig.begin();
    rig.wait_started(1);
    let handle = finish_detached_test(&rig, &session);
    rig.open_gate(1);
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();
    rig.wait_started(2);
    assert_eq!(
        rig.prompt(2),
        format!("`ignite test {handle}` finished (exit 0).\nCommand output:\n    passed")
    );

    // The worker leaves the reply in the database and ends two more turns idle.
    end_second_turn(&rig, &session);
    rig.wait_started(3);
    assert_eq!(rig.prompt(3), block_text(&TicketId::new(TICKET).unwrap()));
    rig.open_gate(3);
    rig.wait_turn(&session, 3);
    rig.daemon.step().unwrap();
    assert!(matches!(
        rig.releases().as_slice(),
        [(ReleaseCause::TakenBack, note)] if note.contains("ended its turn twice")
    ));
    assert_eq!(rig.invocations(), 3);
}
