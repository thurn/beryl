//! The main loop: pops events in order and hands each to every part, starting the commands the
//! parts ask for, until [`Event::End`] at the end of the measured window.
//!
//! The run starts at the snapshot's warm-up start (or the window's start, if earlier), so parts
//! can fill their records before the measured window begins.

use crate::agents::Agents;
use crate::builds::Builds;
use crate::defects::Defects;
use crate::events::{Effects, Event, EventQueue, LogRow, Part};
use crate::gate::Gate;
use crate::scenario::{Scenario, ScenarioError};
use crate::snapshot::Snapshot;
use crate::state::State;
use crate::time::SimTime;
use crate::tip::Tip;
use crate::upkeep::Upkeep;
use crate::world::World;

/// What one run produced.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub log: Vec<LogRow>,
    /// Events handled, including the last.
    pub events: u64,
    pub started: SimTime,
    pub ended: SimTime,
}

/// Runs `scenario` over `snapshot` with `seed`.
pub fn run(snapshot: &Snapshot, scenario: &Scenario, seed: u64) -> Result<Outcome, ScenarioError> {
    let (from, to) = scenario.window()?;
    let started = SimTime::from_timestamp(snapshot.meta.warmup_from).min(from);
    let mut queue = EventQueue::new();
    for (at, index) in scenario.timeline()? {
        queue.push(at.max(started), Event::ScenarioChange(index));
    }
    queue.push(to, Event::End);

    let mut state = State::new(scenario.clone());
    let mut world = World::new(snapshot, scenario, seed);
    let mut parts: Vec<Box<dyn Part>> = vec![
        Box::new(Builds::new(snapshot, scenario, seed)),
        Box::new(Agents::new(snapshot, scenario, seed)),
        Box::new(Gate::new(snapshot, scenario, seed)),
        Box::new(Tip::new(snapshot, scenario, seed)),
        Box::new(Defects::new(snapshot, scenario, seed)),
        Box::new(Upkeep::new(snapshot, scenario, seed)),
    ];
    let mut log = Vec::new();
    let mut events = 0;
    let mut now = started;
    while let Some((at, event)) = queue.pop() {
        now = at;
        events += 1;
        if let Event::ScenarioChange(index) = event {
            state.scenario = state.scenario.with_change(index)?;
            state.timeline += 1;
        }
        let mut fx = Effects::default();
        world.handle(now, &event, &mut state, &mut fx);
        for part in &mut parts {
            part.handle(now, &event, &mut state, &mut fx);
        }
        // Starting a command can ask for more (a scheduler that starts it at once logs it).
        while !fx.start.is_empty() {
            for spec in std::mem::take(&mut fx.start) {
                world.start(now, spec, &mut state, &mut fx);
            }
        }
        for (at, next) in fx.at {
            queue.push(at.max(now), next);
        }
        log.extend(fx.log);
        if event == Event::End {
            break;
        }
    }
    Ok(Outcome {
        log,
        events,
        started,
        ended: now,
    })
}
