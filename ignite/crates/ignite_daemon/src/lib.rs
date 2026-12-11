//! The daemon: one long-running process per machine. It hands out cores and build trees, runs
//! every heavy command under a supervisor, keeps the result cache, lands tickets, verifies tips,
//! drives the pool of workers and records what everything cost.
//!
//! Each verb the client sends is a [`server::Verb`] registered with [`server::Registry`].

// `main` is the module that wires the daemon together, not a binary: `autobins = false` in
// Cargo.toml keeps Cargo from building it as one. The lint fires before attributes on the item
// are seen, so it is allowed for the crate.
#![allow(special_module_name)]

pub mod actions;
pub mod adopt;
pub mod build;
pub mod cache;
pub mod checks;
pub mod claim;
pub mod clid;
pub mod cloud;
pub mod cloud_hub;
pub mod cloud_launch;
pub mod cloud_preflight;
pub mod cloud_preflight_scope;
pub mod cloud_progress;
pub mod cloud_save;
pub mod cloud_trees;
pub mod cloud_version;
pub mod crash;
mod daemon_log;
pub mod delegate;
pub mod deploy;
pub mod dispatchd;
pub mod doctor;
pub mod emergency;
pub mod fleet_notice;
pub mod handles;
pub mod host;
pub mod hubclient;
pub mod idle;
pub mod justiciar;
pub mod land;
pub mod loop_health;
pub mod machine_lock;
pub mod main;
pub mod manifests;
pub mod metrics;
pub mod mirror;
pub mod monitor;
pub mod outbox;
pub mod pool;
pub mod rush;
pub mod sched;
pub mod server;
pub mod session_title;
pub(crate) mod state_volume;
pub mod steps;
pub mod stop;
pub mod stop_overdue;
pub mod supervise;
#[cfg(test)]
mod test_process;
#[cfg(test)]
mod testhub;
pub mod tip;
pub mod trees;
pub mod trees_verb;
pub mod update;
pub mod verbproc;
pub mod verdicts;
pub mod wrap;
