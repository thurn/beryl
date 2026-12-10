//! Periodic maintenance of the main checkout's object store, which every leased tree shares
//! (see [`ignite_git::upkeep`]).

use std::thread;
use std::time::Duration;

use super::loops::Parts;

/// How long after the daemon starts the first pass runs. The daemon restarts on every update,
/// often more than once an hour, so waiting a whole period first could mean no pass ever ran.
const FIRST_AFTER: Duration = Duration::from_mins(5);
/// How often a pass runs after the first.
const EVERY: Duration = Duration::from_hours(1);
/// How long a pass may go unfinished before `ignite doctor` calls the loop stuck. A full repack
/// of a large store with two threads can take many minutes.
const STALLS_AFTER: Duration = Duration::from_hours(3);

impl Parts {
    /// Runs [`ignite_git::upkeep::run`] on the main checkout every [`EVERY`]. A round fails when
    /// the store is still past Git's limits afterwards, so `ignite doctor` reports a store that
    /// maintenance does not keep compact.
    pub(super) fn spawn_git_upkeep(&self) {
        let repo = self.ctx.repo.clone();
        self.start_loop("ignite-git-upkeep", STALLS_AFTER, move |ticker| {
            thread::sleep(FIRST_AFTER);
            loop {
                ticker.round(|| {
                    crate::steps::step("maintaining the git object store");
                    ignite_git::upkeep::run(&repo)
                        .map_err(|error| format!("git maintenance: {error}"))?;
                    let left = ignite_git::upkeep::count(&repo)
                        .map_err(|error| format!("counting git objects: {error}"))?;
                    if left.over_limits() {
                        let problem = format!(
                            "git maintenance left {} loose objects and {} packs in {}",
                            left.loose,
                            left.packs,
                            repo.display()
                        );
                        eprintln!("ignite: {problem}");
                        return Err(problem);
                    }
                    Ok(())
                });
                thread::sleep(EVERY);
            }
        });
    }
}
