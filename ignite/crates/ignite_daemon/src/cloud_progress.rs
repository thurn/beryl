//! The progress reports of a cloud session's long verbs.
//!
//! A cloud session's shell stays attached to `ignite check` or `ignite land` while it runs,
//! which can take hours, and its transcript posts nothing to the hub meanwhile. The records of
//! a verb's commands reach the hub only as each command ends, so a single long test batch, or a
//! landing's wait for cores, sends nothing for half an hour or more. Codex Cloud does not report
//! when a thread's turn started either. Without another sign of life, the cloud launcher could
//! not tell such a session from a stalled one, and the worker guide told sessions to release
//! rather than start a command that might run past two hours.
//!
//! So each long verb of a cloud session runs inside a [`ProgressVerb`], which sends
//! `POST /cloud/v1/progress` naming the verb when it starts and every
//! [`PROGRESS_INTERVAL_S`] until it returns. The hub keeps the latest report on the session's
//! work token, stamped with the hub's clock, and the launcher counts it as the session's
//! activity (`ignite_core::cli::cloud::watch`). A verb whose command hangs is still ended by
//! that command's hang limit, and the work token's 24-hour life still ends every report.

use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ignite_core::ids::Handle;
use ignite_core::protocol::client::{Reply, Request};
use ignite_core::protocol::cloud::{
    CloudGateExit, CloudGateFailure, MAX_GATE_EVIDENCE_BYTES, PROGRESS_INTERVAL_S,
};
use ignite_core::traits::Result;
use ignite_hub::routes::cloud::redact_text;

use crate::server::{Context, Verb};

/// Where the daemon reports a gate that exited before finishing.
pub trait GateFailureSink: Send + Sync {
    fn failure(&self, report: &CloudGateFailure) -> Result<()>;
}

impl GateFailureSink for crate::cloud_hub::CloudHub {
    fn failure(&self, report: &CloudGateFailure) -> Result<()> {
        self.report_gate_failure(report)
    }
}

/// The last stage survives even if the process dies before the mirror sends it to the daemon.
pub(crate) fn stage_file(home: &Path, handle: &Handle) -> PathBuf {
    crate::verbproc::folder(home, handle).join("gate-stage")
}

pub(crate) fn save_stage(path: &Path, stage: &str) {
    let partial = path.with_extension("partial");
    if fs::write(&partial, evidence(stage)).is_ok() {
        let _ = fs::rename(partial, path);
    }
}

pub(crate) fn save_gate_error(home: &Path, handle: &Handle, error: &str) {
    let _ = fs::write(
        crate::verbproc::folder(home, handle).join("gate-error"),
        evidence(error),
    );
}

pub(crate) fn gate_failure(
    home: &Path,
    handle: &Handle,
    verb: &str,
    status: Option<ExitStatus>,
    mirrored_stage: Option<&str>,
) -> CloudGateFailure {
    let stage = read_evidence(&stage_file(home, handle))
        .filter(|stage| !stage.trim().is_empty())
        .unwrap_or_else(|| evidence(mirrored_stage.unwrap_or("starting")));
    let error = read_evidence(&crate::verbproc::folder(home, handle).join("gate-error"))
        .unwrap_or_default();
    CloudGateFailure {
        handle: handle.clone(),
        verb: verb.to_owned(),
        exit: status.map_or(CloudGateExit::Unknown, exit_of),
        stage,
        error,
    }
}

fn read_evidence(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(2 * MAX_GATE_EVIDENCE_BYTES as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(evidence(&String::from_utf8_lossy(&bytes)))
}

fn exit_of(status: ExitStatus) -> CloudGateExit {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        if let Some(signal) = status.signal() {
            return CloudGateExit::Signal(signal);
        }
    }
    status
        .code()
        .map_or(CloudGateExit::Unknown, CloudGateExit::Code)
}

fn evidence(text: &str) -> String {
    let end = text.floor_char_boundary(2 * MAX_GATE_EVIDENCE_BYTES);
    let mut text = redact_text(&text[..end]);
    text.truncate(text.floor_char_boundary(MAX_GATE_EVIDENCE_BYTES));
    text
}

/// Where a running verb's progress goes: the session's hub.
pub trait ProgressSink: Send + Sync {
    /// Reports that `verb` still runs.
    fn progress(&self, verb: &str) -> Result<()>;
}

/// A long verb of a cloud session that reports its progress while it runs.
pub struct ProgressVerb {
    pub inner: Box<dyn Verb>,
    pub sink: Arc<dyn ProgressSink>,
    pub interval: Duration,
}

impl ProgressVerb {
    /// Wraps `verb` so that it reports to `sink` every [`PROGRESS_INTERVAL_S`] while it runs.
    pub fn wrap(verb: Box<dyn Verb>, sink: Arc<dyn ProgressSink>) -> Box<dyn Verb> {
        Box::new(ProgressVerb {
            inner: verb,
            sink,
            interval: Duration::from_secs_f64(PROGRESS_INTERVAL_S),
        })
    }
}

impl Verb for ProgressVerb {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        let _beat = Heartbeat::start(self.sink.clone(), self.inner.name(), self.interval);
        self.inner.run(ctx, req)
    }

    fn run_streaming(
        &self,
        ctx: &Context,
        req: &Request,
        progress: Option<&mut dyn FnMut(&str) -> bool>,
    ) -> Reply {
        let _beat = Heartbeat::start(self.sink.clone(), self.inner.name(), self.interval);
        self.inner.run_streaming(ctx, req, progress)
    }

    fn keeps_its_own_wait(&self) -> bool {
        self.inner.keeps_its_own_wait()
    }

    fn needs_the_tree_lease(&self) -> bool {
        self.inner.needs_the_tree_lease()
    }

    fn blocks_update(&self) -> bool {
        self.inner.blocks_update()
    }

    fn holds_the_tree(&self) -> bool {
        self.inner.holds_the_tree()
    }

    fn waits_for_a_held_tree(&self) -> bool {
        self.inner.waits_for_a_held_tree()
    }
}

/// The thread that reports one verb's progress until it is dropped.
pub struct Heartbeat {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<u32>>,
}

impl Heartbeat {
    /// Reports `verb` to `sink` at once, on the calling thread, and then every `interval` on a
    /// thread of its own. A failed report is said once on standard error and never ends the
    /// verb: the session's work matters more than its report.
    pub fn start(sink: Arc<dyn ProgressSink>, verb: &str, interval: Duration) -> Heartbeat {
        let verb = verb.to_owned();
        let mut warned = false;
        let mut report = move |verb: &str| {
            if let Err(error) = sink.progress(verb)
                && !std::mem::replace(&mut warned, true)
            {
                eprintln!("ignite: {verb}'s progress did not reach the hub: {error}");
            }
        };
        report(&verb);
        let (stop, stopped) = mpsc::channel::<()>();
        let thread = thread::Builder::new()
            .name("ignite-cloud-progress".to_owned())
            .spawn(move || {
                let mut sent = 1;
                while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(interval) {
                    report(&verb);
                    sent += 1;
                }
                sent
            })
            .ok();
        Heartbeat {
            stop: Some(stop),
            thread,
        }
    }

    /// Stops the reports and waits for the thread, returning how many it sent. Dropping a
    /// [`Heartbeat`] stops it without waiting, so a report still in flight never holds up the
    /// verb's reply.
    pub fn finish(mut self) -> u32 {
        self.stop.take();
        self.thread
            .take()
            .and_then(|thread| thread.join().ok())
            .unwrap_or(1)
    }
}

impl Drop for Heartbeat {
    fn drop(&mut self) {
        self.stop.take();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Condvar, Mutex};

    use super::*;

    /// A hub that counts the reports it is sent, and can be waited on for a count.
    #[derive(Default)]
    struct Counting {
        verbs: Mutex<Vec<String>>,
        changed: Condvar,
    }

    impl ProgressSink for Counting {
        fn progress(&self, verb: &str) -> Result<()> {
            self.verbs.lock().unwrap().push(verb.to_owned());
            self.changed.notify_all();
            Err(ignite_core::traits::Error::Unreachable("down".to_owned()))
        }
    }

    impl Counting {
        fn wait_for(&self, count: usize) {
            let verbs = self.verbs.lock().unwrap();
            drop(self.changed.wait_while(verbs, |verbs| verbs.len() < count));
        }
    }

    #[test]
    fn a_verb_reports_at_once_then_repeatedly_until_it_ends_even_when_the_hub_is_down() {
        let sink = Arc::new(Counting::default());
        let as_sink: Arc<dyn ProgressSink> = sink.clone();
        let beat = Heartbeat::start(as_sink, "land", Duration::ZERO);
        // The first report is sent before the verb starts its work.
        assert!(!sink.verbs.lock().unwrap().is_empty());
        sink.wait_for(3);
        let sent = beat.finish();
        let verbs = sink.verbs.lock().unwrap().clone();
        // Nothing is sent after the heartbeat is finished.
        assert_eq!(verbs.len(), sent as usize);
        assert!(verbs.iter().all(|verb| verb == "land"), "{verbs:?}");
    }

    #[test]
    fn a_long_interval_sends_only_the_first_report() {
        let sink = Arc::new(Counting::default());
        let as_sink: Arc<dyn ProgressSink> = sink.clone();
        let beat = Heartbeat::start(as_sink, "check", Duration::from_secs(3600));
        assert_eq!(beat.finish(), 1);
        assert_eq!(*sink.verbs.lock().unwrap(), vec!["check".to_owned()]);
    }
}
