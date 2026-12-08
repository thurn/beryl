use std::os::unix::fs::PermissionsExt as _;

use ignite_core::protocol::cloud::{CloudGateExit, CloudGateFailure};

use super::*;
use crate::cloud_progress::GateFailureSink;
use crate::server::NativeStarter;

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
