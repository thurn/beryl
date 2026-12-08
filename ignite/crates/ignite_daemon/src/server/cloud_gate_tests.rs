use std::os::unix::fs::PermissionsExt as _;
use std::sync::mpsc::{self, Sender};

use ignite_core::protocol::cloud::{CloudGateExit, CloudGateFailure};
use ignite_core::protocol::host::{BuildWho, PROTOCOL_VERSION};
use ignite_os::ipc::Ipc as _;

use super::*;
use crate::cloud_progress::GateFailureSink;
use crate::server::wire::cloud::CloudListener;
use crate::server::{NativeStarter, exchange_cloud, serve_cloud};
use crate::verbproc::SocketHost;

#[derive(Default)]
struct GateReports(Mutex<Vec<CloudGateFailure>>);

impl GateFailureSink for GateReports {
    fn failure(&self, report: &CloudGateFailure) -> Result<()> {
        lock(&self.0).push(report.clone());
        Ok(())
    }
}

#[test]
fn the_daemon_reports_a_cloud_gate_process_that_exits_without_a_reply() {
    let machine = Machine::new("cloud-gate", false);
    let script = machine.scratch.home.join("verb");
    let sink = Arc::new(GateReports::default());
    let home = machine.scratch.home.clone();
    let server = machine.daemon_over(
        None,
        Arc::new(NativeStarter {
            executable: script.clone(),
            home: home.clone(),
            repo: home,
            hostname: "cloud-session".to_owned(),
            cloud: true,
        }),
        Some(sink.clone()),
    );

    for (action, exit, verdict) in [
        ("kill -KILL $$", CloudGateExit::Signal(9), "interrupted"),
        ("exit 101", CloudGateExit::Code(101), "failed"),
        ("exit 0", CloudGateExit::Code(0), "interrupted"),
    ] {
        fs::write(
            &script,
            format!(
                "#!/bin/sh\n\
                 printf '%s' 'running the last gate stage' > \"$IGNITE_HOME/verbs/$3/gate-stage\"\n\
                 printf '%s' 'igcw_0123abcd' > \"$IGNITE_HOME/verbs/$3/gate-error\"\n\
                 {action}\n"
            ),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        let reply = server.handle(&request("land", 10));
        assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
        let last = lock(&sink.0).pop().expect("reported before answering");
        assert_eq!(last.verb, "land");
        assert_eq!(last.exit, exit);
        assert_eq!(last.verdict(), verdict);
        assert_eq!(last.stage, "running the last gate stage");
        assert_eq!(last.error, "igcw_[redacted]");
        assert_eq!(machine.ran_in_daemon("land"), 0);
    }
}

struct WaitingGate {
    started: Sender<Handle>,
    home: PathBuf,
}

struct WaitingChild {
    _lock: crate::verbproc::VerbLock,
}

impl VerbChild for WaitingChild {
    fn exited(&mut self) -> bool {
        false
    }
}

impl VerbStarter for WaitingGate {
    fn start(&self, handle: &Handle) -> io::Result<Box<dyn VerbChild>> {
        let held = crate::verbproc::hold(&self.home, handle)?.expect("new gate lock");
        self.started.send(handle.clone()).unwrap();
        Ok(Box::new(WaitingChild { _lock: held }))
    }
}

struct OwnerCommand;

impl Verb for OwnerCommand {
    fn name(&self) -> &'static str {
        "owner-command"
    }

    fn run(&self, _ctx: &Context, _req: &Request) -> Reply {
        Reply::text(Exit::Success, "owner's verdict")
    }
}

#[test]
fn a_cloud_socket_owner_keeps_another_clients_gate_connected_in_either_reply_order() {
    let owner_request = request("owner-command", 10);
    let owner_verdict = Reply::text(Exit::Success, "owner's verdict");

    for owner_first in [true, false] {
        let machine = Machine::new(
            if owner_first {
                "own-first"
            } else {
                "gate-first"
            },
            false,
        );
        let (signal, started) = mpsc::channel();
        let server = machine.daemon_over(
            None,
            Arc::new(WaitingGate {
                started: signal,
                home: machine.scratch.home.clone(),
            }),
            Some(Arc::new(GateReports::default())),
        );
        server.register_late(Box::new(OwnerCommand));
        let socket = machine
            .scratch
            .home
            .join("d.sock")
            .to_str()
            .unwrap()
            .to_owned();
        let listener = ignite_os::Native.listen(&socket).unwrap();
        let serving = CloudListener::start(server.clone(), listener).unwrap();
        let client_socket = socket.clone();
        let client = std::thread::spawn(move || {
            exchange_cloud(&client_socket, &request("land", 10), None).unwrap()
        });
        let handle = started.recv_timeout(Duration::from_secs(10)).unwrap();
        let finish_owner = || {
            assert_eq!(
                exchange_cloud(&socket, &owner_request, None).unwrap(),
                owner_verdict
            );
            serving.owner_finished();
        };
        if owner_first {
            finish_owner();
        }

        let verdict = finish_gate(&machine, &socket, handle);
        assert_eq!(client.join().unwrap(), verdict);
        if !owner_first {
            finish_owner();
        }

        serving.wait_for_idle();
        let late = exchange_cloud(&socket, &owner_request, None).unwrap();
        assert_eq!(late.exit, Exit::Unreachable, "{}", late.text);
        assert!(
            late.text.contains("retry the same command"),
            "{}",
            late.text
        );
        serving.stop_when_idle(&socket);

        let listener = ignite_os::Native.listen(&socket).unwrap();
        let retried = serve_cloud(server, &socket, listener, || {
            exchange_cloud(&socket, &owner_request, None).unwrap()
        });
        assert_eq!(retried, owner_verdict);
    }
}

fn finish_gate(machine: &Machine, socket: &str, handle: Handle) -> Reply {
    let host = SocketHost {
        socket: socket.to_owned(),
        cwd: context().repo,
    };
    let hello = host
        .hello(&Hello {
            handle: handle.clone(),
            protocol: PROTOCOL_VERSION,
            executable: "87631b5".to_owned(),
            pid: std::process::id(),
        })
        .expect("the gate reaches host-hello after the owner reads its reply");
    assert!(hello.running);
    let build = Build {
        request_id: RequestId::new(handle.clone(), 1),
        handle: handle.clone(),
        first_asked_at: T0,
        tree: TreeId::new("gate-tree").unwrap(),
        product: "compiler".to_owned(),
        packages: Vec::new(),
        who: BuildWho {
            class: Class::Land,
            ticket: None,
            session: None,
            retry_failure: false,
            reserve: None,
        },
    };
    loop {
        match host.build(&build).unwrap() {
            BuildReply::Waiting { .. } => {}
            BuildReply::Built { .. } => break,
            other => panic!("unexpected compiler reply: {other:?}"),
        }
    }
    let verdict = Reply::text(Exit::Success, "gate's verdict");
    assert!(
        crate::handles::finish_in_row(&lock(&machine.db), &handle, &verdict, false, T0).unwrap()
    );
    // The watcher can also deliver the saved reply and let the socket close first.
    let _ = host.finished(&Finished { handle });
    verdict
}
