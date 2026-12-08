//! Observes a verb process until it writes its reply or exits.

use std::fmt::Write as _;
use std::process::ExitStatus;
use std::sync::Arc;

use ignite_core::ids::Handle;
use ignite_core::protocol::client::{Exit, Reply};

use super::{Shared, Stall, VerbChild};
use crate::handles::lock;
use crate::server::{Verb, resume};

/// Watches `handle`'s verb process until its handle finishes; runs the verb again with `rerun`,
/// or ends it `incomplete` without one, if the process ends first. With `stall`, ends the
/// process once it makes no progress for the stall's limit (see `server/stalled.rs`).
pub(in crate::server) fn watch(
    shared: Shared,
    handle: &Handle,
    mut child: Option<Box<dyn VerbChild>>,
    rerun: Option<Arc<dyn Verb>>,
    mut stall: Option<Stall>,
) {
    let name = format!("ignite-watch-{handle}");
    let watched = handle.clone();
    let spawned = std::thread::Builder::new().name(name).spawn(move || {
        let handle = watched;
        loop {
            std::thread::sleep(shared.watch);
            if shared.server.upgrade().is_none() {
                return;
            }
            if shared.deliver_if_finished(&handle) {
                return;
            }
            let ended = match child.as_mut() {
                Some(child) => child.exited(),
                None => !crate::verbproc::alive(&shared.home, &handle),
            };
            if !ended {
                if let Some(stall) = stall.as_mut() {
                    stall.look(&shared, &handle);
                }
                continue;
            }
            // The process writes its reply before it exits.
            if shared.deliver_if_finished(&handle) {
                return;
            }
            let status = child.as_ref().and_then(|child| child.status());
            died(&shared, &handle, rerun, status);
            return;
        }
    });
    if let Err(error) = spawned {
        eprintln!("ignite: cannot watch the verb process of {handle}: {error}");
    }
}

/// The verb process of `handle` ended without writing its reply.
fn died(
    shared: &Shared,
    handle: &Handle,
    rerun: Option<Arc<dyn Verb>>,
    status: Option<ExitStatus>,
) {
    let Some(db) = &shared.db else {
        return;
    };
    let found = crate::handles::running_request(&lock(db), handle);
    let Ok(Some((verb, request))) = found else {
        return;
    };
    eprintln!("ignite: the verb process of `ignite {verb}` ({handle}) ended without a reply");
    if let Some(sink) = &shared.cloud_failures {
        let stage = shared
            .steps
            .by_handle(handle)
            .and_then(|work| work.view().step);
        let report = crate::cloud_progress::gate_failure(
            &shared.home,
            handle,
            &verb,
            status,
            stage.as_deref(),
        );
        shared.bury(handle);
        if let Some(host) = &shared.host {
            host.abandon_cloud_gate(handle);
        }
        let mut reply = Reply::text(
            Exit::CheckFailed,
            format!(
                "{}   `ignite {verb}` ({handle}) before writing a verdict ({}).\nLast stage: {}",
                report.verdict(),
                report.exit,
                report.stage,
            ),
        );
        if let Err(error) = sink.failure(&report) {
            let _ = write!(
                reply.text,
                "\nhub      gate failure could not be reported: {error}"
            );
        }
        reply.json = Some(serde_json::json!(report));
        shared.handles.finish_incomplete(handle, reply);
        return;
    }
    shared.bury(handle);
    let rerun = rerun.ok_or("it cannot be run again safely");
    // On a thread of the daemon: a verb process that died under a running daemon may die again
    // the same way, and starting another each time would never end.
    resume::run_again(
        shared,
        handle,
        &verb,
        rerun.map(|verb| (verb, request)),
        false,
    );
}
