//! Historical attribution of a failure a landing already confirmed at its exact base, or of a
//! tip failure whose slow reporter handed the search to this faster machine. The hub keeps the
//! pending search and says which machine runs it. Each attempt runs as an internal verb with
//! its own tree leases.

use ignite_core::protocol::hub::RunStage;
use std::sync::Arc;

use ignite_core::ids::{Commit, Handle};
use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_core::protocol::hub::{LandingAttribution, RegressionAttribution, RegressionReport};
use ignite_core::protocol::{Class, Outcome};
use ignite_core::tipround::CulpritSearch;
use ignite_core::traits::{Error, Result};

use super::Landing;
use crate::checks::RunOptions;
use crate::handles::Waited;
use crate::server::{Context, Server, Verb, error_reply};
use crate::steps;
use crate::tip::{Fresh, bisect, ticketed_landings, with_culprit};

pub(crate) const NAME: &str = "landing-attribution";

pub(crate) struct AttributionVerb {
    pub landing: Arc<Landing>,
    pub landing_trees: usize,
}

pub(crate) struct ActiveSearch {
    handle: Handle,
    pending: Option<LandingAttribution>,
    retired: bool,
}

impl AttributionVerb {
    /// Starts one queued search at a time and stops it when the hub retires its assignment.
    pub fn drive(
        self: &Arc<Self>,
        ctx: &Context,
        server: &Server,
        active: &mut Option<ActiveSearch>,
    ) -> Result<()> {
        if active.is_none() {
            *active = server
                .running_internal(NAME)
                .map(|(handle, request)| ActiveSearch {
                    handle,
                    pending: request
                        .as_ref()
                        .and_then(|request| Self::pending(request).ok()),
                    retired: false,
                });
        }
        if let Some(search) = active {
            let handles = server.handles();
            match handles.wait(&search.handle, 0, None) {
                Waited::Running(_) => {
                    if !search.retired
                        && let Some(pending) = &search.pending
                        && !ctx.hub.landing_attribution_current(pending)?
                        && server.stop_internal(&search.handle)
                    {
                        search.retired = true;
                        eprintln!(
                            "ignite: stopping historical attribution {} for {} ({}) \
                             after the hub retired it",
                            search.handle, pending.baseline.report.check, pending.ticket
                        );
                    }
                    return Ok(());
                }
                Waited::Done(reply) | Waited::Interrupted(reply) => {
                    handles.delivered(&search.handle);
                    let retired = search.retired;
                    *active = None;
                    if reply.exit != Exit::Success && !retired {
                        return Err(Error::Io(reply.text));
                    }
                }
                Waited::Unknown => *active = None,
            }
        }
        // A full emergency pauses heavy work, and a search builds and runs checks in landing
        // trees. The hub keeps the search queued until the emergency ends.
        if server.emergency_pausing_loops().is_some() {
            return Ok(());
        }
        *active = match ctx.hub.next_landing_attribution()? {
            Some(pending) => Some(ActiveSearch {
                handle: server.start_internal(self.clone(), Self::request(ctx, &pending)?),
                pending: Some(pending),
                retired: false,
            }),
            None => None,
        };
        Ok(())
    }

    fn pending(req: &Request) -> Result<LandingAttribution> {
        let [pending] = req.args.as_slice() else {
            return Err(Error::Invalid(
                "expected a pending landing attribution".to_owned(),
            ));
        };
        serde_json::from_str(pending).map_err(|error| Error::Invalid(error.to_string()))
    }

    pub fn request(ctx: &Context, pending: &LandingAttribution) -> Result<Request> {
        Ok(Request {
            verb: NAME.to_owned(),
            args: vec![serde_json::to_string(pending).map_err(|e| Error::Invalid(e.to_string()))?],
            cwd: ctx.repo.clone(),
            session: None,
            wait_s: 0,
            pid: None,
        })
    }

    /// Returns false if the search needs a spare landing tree and none is free yet.
    fn attribute(&self, ctx: &Context, pending: LandingAttribution) -> Result<bool> {
        let report = pending.baseline.report;
        steps::step(format!("searching for the culprit of {}", report.check));
        let range = match self
            .landing
            .trees
            .commit_paths(&ctx.repo, &report.last_good, &report.first_bad)
            .and_then(|commits| ticketed_landings(ctx, commits))
        {
            Err(error @ Error::Unreachable(_)) => return Err(error),
            range => range,
        };
        let mut busy = false;
        let culprit = range.map(|landings| {
            bisect(
                &landings,
                &pending.baseline.inputs,
                &report.last_good,
                |at, fresh| {
                    if steps::stop_requested() {
                        return Some(Outcome::Incomplete);
                    }
                    match self.probe(ctx, &report, at, fresh) {
                        Ok(Probe::Checked(outcome)) => outcome,
                        Ok(Probe::Busy) => {
                            busy = true;
                            None
                        }
                        Err(error) => {
                            eprintln!("ignite: probing {} at {at}: {error}", report.check);
                            Some(Outcome::Incomplete)
                        }
                    }
                },
            )
        });
        if steps::stop_requested() || (busy && self.landing_trees > 1) {
            return Ok(false);
        }
        let report = if busy {
            let mut report = report;
            report.search = Some(CulpritSearch::NotRun {
                why: "this machine has no spare landing tree for historical checks".to_owned(),
            });
            report
        } else {
            with_culprit(report, culprit)
        };
        ctx.hub.attribute_regression(&RegressionAttribution {
            ticket: pending.ticket,
            report,
            assignment: pending.assignment,
        })?;
        Ok(true)
    }

    fn probe(
        &self,
        ctx: &Context,
        report: &RegressionReport,
        at: &Commit,
        fresh: Fresh,
    ) -> Result<Probe> {
        let Some(tree) = self.landing.trees.lease_landing_keeping(NAME, at, 1)? else {
            return Ok(Probe::Busy);
        };
        let options = RunOptions {
            verb: NAME.to_owned(),
            class: Class::Tip,
            // A search through history is neither part of a landing gate nor of a tip round.
            stage: RunStage::Other,
            rerun: fresh == Fresh::Uncached,
            ticket: None,
            session: None,
            reserve: None,
        };
        let outcome = self
            .landing
            .gate
            .run_checks(ctx, &tree, std::slice::from_ref(&report.check), &options)
            .into_iter()
            .find(|probe| probe.check == report.check && probe.platform == report.platform)
            .map(|probe| probe.outcome);
        self.landing
            .trees
            .release_landing(&tree.tree, (!steps::stop_requested()).then_some(at))?;
        Ok(Probe::Checked(outcome))
    }
}

enum Probe {
    Checked(Option<Outcome>),
    Busy,
}

impl Verb for AttributionVerb {
    fn name(&self) -> &str {
        NAME
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        steps::set_class(Class::Tip);
        let pending = match Self::pending(req) {
            Ok(pending) => pending,
            Err(error) => return error_reply(&error),
        };
        match self.attribute(ctx, pending) {
            Ok(true) => Reply::text(Exit::Success, "recorded historical attribution"),
            Ok(false) => Reply::text(Exit::Success, "historical attribution remains queued"),
            Err(error) => error_reply(&error),
        }
    }
}
