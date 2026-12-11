//! The `machines`, `machine_states` and `outside_load` tables, from the hub's `machines`,
//! `machine_snapshots`, `fleet_changes` and the window's commands.
//!
//! - A fleet machine is one whose daemon made a command in the window. Its cores and memory are
//!   those of its last snapshot in the window, its worker slots the most workers any snapshot
//!   saw running, and its tree slots the most build tree slots any snapshot reported. Two hub
//!   machines with one hostname (a machine whose operating system was replaced) are one machine,
//!   the newer one's facts winning.
//! - A machine's speed is `ignite_core::machine_speed::measure` over the window's commands, as
//!   the hub measures it: a "check" is one family's command of one verb. Cloud containers are
//!   measured together as one machine, beside the fleet, and each takes that speed: no one
//!   container runs enough to be measured alone (the hub leaves them out for that reason).
//! - A cloud container exists from its first command's start to its last command's end. Its
//!   cores are the 95th percentile of its commands' CPU over wall time, rounded up. No record
//!   gives a container's memory, so each has 16 GB; it runs one worker in one tree.
//! - `tip_build_cores` comes from the configuration at the window's end, through
//!   `ignite_core::capacity::derive_for`, so that a machine without a setting gets the derived
//!   count.
//! - A machine's state at the warm-up's start is the state in the last fleet settings saved
//!   before it, or, when none was, in the first saved after it. A state span ends when the
//!   settings change it, and the last one is open.

use std::collections::BTreeMap;

use ignite_core::capacity::{self, MachineFacts};
use ignite_core::config::{Config, Os};
use ignite_core::machine_speed::{self, Run};
use ignite_core::time::Timestamp;
use rusqlite::params;
use serde_json::Value;

use crate::snapshot::{Command, Machine, MachineSpan, OutsideLoad, SnapshotError};

use super::{Source, time};

/// The prefix of a cloud session's container in a record's `machine`.
const CLOUD: &str = "cloud-";
/// The one name cloud containers are measured under together.
const CLOUD_POOL: &str = "cloud";
/// The memory assumed for a cloud container, in megabytes.
const CLOUD_MEMORY_MB: u64 = 16_384;

/// What the window's machine snapshots say.
pub(super) struct Load {
    pub rows: Vec<OutsideLoad>,
    /// By machine name: (logical cores, physical cores, memory) of the last snapshot, the most
    /// running workers and the most tree slots.
    facts: BTreeMap<String, Facts>,
}

#[derive(Default)]
struct Facts {
    logical: u32,
    physical: u32,
    memory_mb: u64,
    workers: u32,
    slots: u32,
}

pub(super) fn load(src: &Source<'_>) -> Result<Load, SnapshotError> {
    let (warm, to) = src.bounds();
    let rows = src.all(
        "SELECT machine, at,
                json_extract(capacity, '$.outside_cores'), cpu_percent,
                idle_workers, working_workers, ready_tickets,
                json_extract(capacity, '$.logical_cores'), json_extract(capacity, '$.physical_cores'),
                json_extract(capacity, '$.memory_mb'), json_extract(capacity, '$.running_workers'),
                json_extract(capacity, '$.build_space.slots')
         FROM machine_snapshots WHERE at >= ?1 AND at < ?2 ORDER BY at, machine",
        params![warm, to],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<f64>>(2)?,
                r.get::<_, Option<f64>>(3)?,
                [r.get::<_, u32>(4)?, r.get::<_, u32>(5)?, r.get::<_, u32>(6)?],
                [
                    r.get::<_, Option<u32>>(7)?,
                    r.get::<_, Option<u32>>(8)?,
                    r.get::<_, Option<u32>>(10)?,
                    r.get::<_, Option<u32>>(11)?,
                ],
                r.get::<_, Option<u32>>(9)?.map(u64::from),
            ))
        },
    )?;
    let mut load = Load {
        rows: Vec::with_capacity(rows.len()),
        facts: BTreeMap::new(),
    };
    for (
        machine,
        at,
        outside,
        cpu,
        [idle, working, ready],
        [logical, physical, running, slots],
        memory,
    ) in rows
    {
        let machine = src.name(&machine);
        let facts = load.facts.entry(machine.clone()).or_default();
        if let (Some(logical), Some(physical)) = (logical, physical) {
            facts.logical = logical;
            facts.physical = physical;
        }
        facts.memory_mb = memory.unwrap_or(facts.memory_mb);
        facts.workers = facts.workers.max(running.unwrap_or(0));
        facts.slots = facts.slots.max(slots.unwrap_or(0));
        load.rows.push(OutsideLoad {
            machine,
            at: time(&at)?,
            outside_cores: outside.unwrap_or(0.0),
            cpu_percent: cpu.unwrap_or(0.0),
            idle_workers: idle,
            working_workers: working,
            ready_tickets: ready,
        });
    }
    Ok(load)
}

fn os(text: &str) -> Os {
    match text {
        "macos" => Os::Macos,
        "windows" => Os::Windows,
        _ => Os::Linux,
    }
}

/// Speeds by machine name, cloud containers pooled under [`CLOUD_POOL`].
fn speeds(commands: &[Command]) -> BTreeMap<String, f64> {
    let run = |c: &Command, machine: String| Run {
        check: format!("{} {}", c.family.as_deref().unwrap_or_default(), c.verb),
        machine,
        seconds: c.wall_s,
    };
    let measured = commands
        .iter()
        .filter(|c| c.family.is_some() && c.wall_s > 0.0);
    let fleet: Vec<Run> = measured
        .clone()
        .filter(|c| !c.machine.starts_with(CLOUD))
        .map(|c| run(c, c.machine.clone()))
        .collect();
    let pooled: Vec<Run> = measured
        .map(|c| {
            let name = if c.machine.starts_with(CLOUD) {
                CLOUD_POOL.to_owned()
            } else {
                c.machine.clone()
            };
            run(c, name)
        })
        .collect();
    let mut speeds: BTreeMap<String, f64> = machine_speed::measure(&fleet)
        .into_iter()
        .map(|(name, speed)| (name, speed.value()))
        .collect();
    // The pooled measurement is relative to its own fastest machine; scale it by a fleet
    // machine both measured.
    let with_cloud = machine_speed::measure(&pooled);
    let anchor = speeds
        .iter()
        .find_map(|(name, &speed)| Some((speed, with_cloud.get(name)?.value())));
    if let (Some(cloud), Some((fleet_speed, pooled_speed))) = (with_cloud.get(CLOUD_POOL), anchor) {
        speeds.insert(
            CLOUD_POOL.to_owned(),
            cloud.value() * fleet_speed / pooled_speed,
        );
    }
    speeds
}

/// The nearest-rank `share` quantile of `values`.
fn quantile(values: &mut [f64], share: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rank = ((share * values.len() as f64).ceil() as usize).clamp(1, values.len());
    values[rank - 1]
}

pub(super) fn machines(
    src: &Source<'_>,
    commands: &[Command],
    load: &Load,
    config: &Config,
) -> Result<Vec<Machine>, SnapshotError> {
    let registered = src.all(
        "SELECT name, os, cores, memory_mb, replaced_by IS NULL FROM machines ORDER BY last_seen",
        [],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, u32>(2)?,
                u64::from(r.get::<_, u32>(3)?),
                r.get::<_, bool>(4)?,
            ))
        },
    )?;
    let speeds = speeds(commands);
    let used: std::collections::BTreeSet<&str> =
        commands.iter().map(|c| c.machine.as_str()).collect();
    let mut fleet: BTreeMap<String, Machine> = BTreeMap::new();
    for (name, os_name, cores, memory, current) in registered {
        if !used.contains(name.as_str()) || (fleet.contains_key(&name) && !current) {
            continue;
        }
        let seen = load.facts.get(&name);
        let logical = seen.map_or(cores, |f| if f.logical > 0 { f.logical } else { cores });
        let physical = seen.map_or(cores, |f| if f.physical > 0 { f.physical } else { cores });
        let memory_mb = seen.map_or(
            memory,
            |f| if f.memory_mb > 0 { f.memory_mb } else { memory },
        );
        let facts = MachineFacts {
            os: os(&os_name),
            logical_cores: logical,
            physical_cores: physical,
            memory_mb,
            disk_total_gb: 0,
        };
        let derived = match config.machine.get(&name) {
            Some(setting) => capacity::derive_for(&facts, setting),
            None => capacity::derive(&facts),
        };
        fleet.insert(
            name.clone(),
            Machine {
                os: os_name,
                physical_cores: physical,
                logical_cores: logical,
                memory_mb,
                speed: speeds.get(&name).copied().unwrap_or(1.0),
                tip_build_cores: derived.tip_build_cores,
                worker_slots: seen.map_or(0, |f| f.workers),
                tree_slots: seen.map_or(0, |f| f.slots),
                kind: "fleet".to_owned(),
                first: None,
                last: None,
                name,
            },
        );
    }
    let mut out: Vec<Machine> = fleet.into_values().collect();
    out.extend(cloud(
        commands,
        speeds.get(CLOUD_POOL).copied().unwrap_or(1.0),
    ));
    Ok(out)
}

fn cloud(commands: &[Command], speed: f64) -> Vec<Machine> {
    let mut by_name: BTreeMap<&str, Vec<&Command>> = BTreeMap::new();
    for c in commands.iter().filter(|c| c.machine.starts_with(CLOUD)) {
        by_name.entry(&c.machine).or_default().push(c);
    }
    by_name
        .into_iter()
        .map(|(name, runs)| {
            let first = runs.iter().map(|c| c.started).min();
            let last = runs.iter().map(|c| c.started.plus_seconds(c.wall_s)).max();
            let mut ratios: Vec<f64> = runs
                .iter()
                .filter(|c| c.wall_s > 0.0)
                .map(|c| c.cpu_s / c.wall_s)
                .collect();
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let cores = (quantile(&mut ratios, 0.95).ceil() as u32).max(1);
            Machine {
                name: name.to_owned(),
                os: "linux".to_owned(),
                physical_cores: cores,
                logical_cores: cores,
                memory_mb: CLOUD_MEMORY_MB,
                speed,
                tip_build_cores: 0,
                worker_slots: 1,
                tree_slots: 1,
                kind: "cloud".to_owned(),
                first,
                last,
            }
        })
        .collect()
}

pub(super) fn states(
    src: &Source<'_>,
    machines: &[Machine],
) -> Result<Vec<MachineSpan>, SnapshotError> {
    let (_, to) = src.bounds();
    let changes = src.all(
        "SELECT at, settings FROM fleet_changes WHERE at < ?1 ORDER BY seq",
        [to],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )?;
    let mut settings: Vec<(Timestamp, BTreeMap<String, String>)> = Vec::new();
    for (at, text) in changes {
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| SnapshotError(format!("fleet_changes.settings: {e}")))?;
        let states = value
            .get("machines")
            .and_then(Value::as_object)
            .map(|machines| {
                machines
                    .iter()
                    .filter_map(|(name, m)| {
                        Some((name.clone(), m.get("state")?.as_str()?.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        settings.push((time(&at)?, states));
    }
    let warm = src.args.warmup_from;
    let mut spans = Vec::new();
    for machine in machines.iter().filter(|m| m.kind == "fleet") {
        let name = &machine.name;
        let at_start = settings
            .iter()
            .rev()
            .find(|(at, s)| *at <= warm && s.contains_key(name))
            .or_else(|| settings.iter().find(|(_, s)| s.contains_key(name)));
        let Some((_, first)) = at_start else {
            continue;
        };
        let mut current = MachineSpan {
            machine: name.clone(),
            state: first[name].clone(),
            began: warm,
            ended: None,
        };
        for (at, states) in settings.iter().filter(|(at, _)| *at > warm) {
            if let Some(state) = states.get(name).filter(|s| **s != current.state) {
                let next = MachineSpan {
                    machine: name.clone(),
                    state: state.clone(),
                    began: *at,
                    ended: None,
                };
                let mut done = std::mem::replace(&mut current, next);
                done.ended = Some(*at);
                spans.push(done);
            }
        }
        spans.push(current);
    }
    Ok(spans)
}

#[cfg(test)]
mod tests {
    use super::quantile;

    #[test]
    fn nearest_rank_quantile() {
        assert!((quantile(&mut [4.0, 1.0, 3.0, 2.0], 0.95) - 4.0).abs() < 1e-9);
        assert!((quantile(&mut [4.0, 1.0, 3.0, 2.0], 0.5) - 2.0).abs() < 1e-9);
        assert!(quantile(&mut [], 0.5).abs() < 1e-9);
    }
}
