//! Starts one calibration after the host has drawn the start screen and settled its assets.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use app_client::Input;
use app_client::command::SessionCommand;
use app_client::settings::Settings;
use serde_json::json;
use vellum_host::{Inbox, spawn_named};
use vellum_search::{calibrate::Calibration, stop::while_stoppable};
use vellum_session::journal;
use vellum_telemetry::{Event, Telemetry, facts::Facts};

use super::Live;

type Calibrator = Box<dyn Fn() -> Option<Calibration> + Send>;

struct Job {
    saved: Option<(String, u32)>,
    telemetry: Option<Weak<Telemetry>>,
    measure: Calibrator,
}

#[derive(Default)]
pub(super) struct Startup {
    job: Option<Job>,
    stop: Option<Arc<AtomicBool>>,
}

impl Live {
    /// Measures a machine whose saved calibration is absent or belongs to another processor.
    /// The session waits for the host's start screen signal before it calls `measure`.
    #[must_use]
    pub fn calibrating(
        mut self,
        settings: Option<&Settings>,
        telemetry: Option<Weak<Telemetry>>,
        measure: Calibrator,
    ) -> Self {
        if let Some(startup) = &mut self.calibration {
            let saved = settings.and_then(|settings| {
                settings.calibrated_effort?;
                Some((
                    settings.calibrated_brand.clone()?,
                    settings.calibrated_cores?,
                ))
            });
            startup.job = Some(Job {
                saved,
                telemetry,
                measure,
            });
        }
        self
    }

    /// A player who starts playing while the startup search is running gets the whole machine.
    pub(super) fn cancel_calibration_for(&mut self, command: &SessionCommand) {
        if matches!(
            command,
            SessionCommand::Start(_)
                | SessionCommand::Resume
                | SessionCommand::PlaygroundStart { .. }
                | SessionCommand::TableSolo(_)
                | SessionCommand::TableHost { .. }
                | SessionCommand::TableJoin { .. }
                | SessionCommand::TableResume(_)
        ) {
            self.calibration = None;
        }
    }
}

impl Startup {
    pub(super) fn start(&mut self, inbox: &Inbox) {
        let Some(job) = self.job.take() else {
            return;
        };
        let facts = Facts::machine();
        // Some hosts lack a processor brand. An empty brand and zero cores represent facts
        // the platform did not supply, so those hosts can still keep a calibration.
        let brand = facts.cpu_brand.unwrap_or_default();
        let cores = facts.cores.unwrap_or_default();
        if job
            .saved
            .as_ref()
            .is_some_and(|(saved_brand, saved_cores)| {
                *saved_brand == brand && *saved_cores == cores
            })
        {
            return;
        }
        let inbox = inbox.clone();
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Some(Arc::clone(&stop));
        // Dropping the handle lets the search notice stop without delaying the session.
        drop(spawn_named("calibration", move || {
            run(job, &inbox, brand, cores, &stop);
        }));
    }
}

impl Drop for Startup {
    fn drop(&mut self) {
        if let Some(stop) = &self.stop {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

fn run(job: Job, inbox: &Inbox, brand: String, cores: u32, stop: &Arc<AtomicBool>) {
    if stop.load(Ordering::Relaxed) {
        return;
    }
    let result = catch_unwind(AssertUnwindSafe(|| {
        while_stoppable(Some(Arc::clone(stop)), || (job.measure)())
    }));
    if stop.load(Ordering::Relaxed) {
        return;
    }
    let Some(Calibration {
        steps_per_second,
        level,
    }) = result.ok().flatten().filter(|calibration| {
        calibration.steps_per_second.is_finite() && calibration.steps_per_second > 0.0
    })
    else {
        journal::warn(
            "calibration",
            "calibration did not measure a search rate",
            json!({}),
        );
        return;
    };
    journal::info(
        "calibration",
        "calibrated",
        json!({ "steps_per_second": steps_per_second, "level": level }),
    );
    if let Some(telemetry) = job.telemetry.and_then(|telemetry| telemetry.upgrade()) {
        telemetry.record(&Event::calibration_done(
            steps_per_second,
            &level.to_string(),
        ));
    }
    inbox.send(Input::Calibrated {
        level,
        brand,
        cores,
    });
}
