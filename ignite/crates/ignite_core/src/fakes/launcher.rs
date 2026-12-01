//! A fake for the command launcher.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::protocol::Usage;
use crate::traits::{CommandSpec, Launcher, RunResult};

use super::{FakeClock, lock};

/// A launcher that runs nothing. A command whose arguments start with a scripted prefix gets
/// that script's result; any other exits 0 at no cost.
#[derive(Debug, Default)]
pub struct FakeLauncher {
    scripts: Mutex<Vec<(Vec<String>, RunResult)>>,
    runs: Mutex<Vec<CommandSpec>>,
    /// A clock each run moves on by the time its result says it waited and ran.
    clock: Mutex<Option<Arc<FakeClock>>>,
}

impl FakeLauncher {
    pub fn script(&self, prefix: &[&str], result: RunResult) {
        let prefix = prefix.iter().map(|s| (*s).to_owned()).collect();
        lock(&self.scripts).push((prefix, result));
    }

    /// Every command run so far, in order.
    pub fn runs(&self) -> Vec<CommandSpec> {
        lock(&self.runs).clone()
    }

    /// Makes each run move `clock` on by its result's `queued_s` and `wall_s` before it
    /// returns, as a real command takes time while it runs.
    pub fn advance_clock(&self, clock: Arc<FakeClock>) {
        *lock(&self.clock) = Some(clock);
    }
}

impl Launcher for FakeLauncher {
    fn run(&self, spec: &CommandSpec) -> RunResult {
        lock(&self.runs).push(spec.clone());
        let result = lock(&self.scripts)
            .iter()
            .find(|(prefix, _)| spec.args.starts_with(prefix))
            .map_or_else(
                || RunResult {
                    exit: Some(0),
                    output: PathBuf::new(),
                    usage: Usage::default(),
                    hung: false,
                },
                |(_, result)| result.clone(),
            );
        if let Some(clock) = lock(&self.clock).as_ref() {
            clock.advance(result.usage.queued_s + result.usage.wall_s);
        }
        result
    }
}
