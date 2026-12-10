//! A cloud landing's builds get the container's cores.
//!
//! On 2026-12-10 a cloud landing was stopped at the 2-hour background limit. The container's 4
//! cores were split as they are on a fleet machine: 2 for the express lane and 2 for tip builds,
//! neither of which a container ever runs, so land work got 1 core. Its `client-tests`,
//! `rust-tests` and `client` builds then ran one after another on that core.

use ignite_core::capacity::{MachineFacts, derive_for_cloud};
use ignite_core::config::{Config, Os};
use ignite_core::manifest::Manifest;
use ignite_core::protocol::Class;
use ignite_core::time::Timestamp;

use crate::sched::{GrantRequest, Ledger, Limits};

const T0: Timestamp = Timestamp::from_millis(1_800_000_000_000);

/// A container as Claude Code cloud gives one: 4 cores, no extra hardware threads.
const CONTAINER: MachineFacts = MachineFacts {
    os: Os::Linux,
    logical_cores: 4,
    physical_cores: 4,
    memory_mb: 16_000,
    disk_total_gb: 70,
};

fn config() -> Config {
    Config::parse(
        "ignite.toml",
        r#"
        [repository]
        remote = "origin"
        staging = "s"
        master = "m"
        trees = "t"
        checks = "c"
        [hub]
        url = "http://h"
        project = "p"
        [gate]
        threshold = 1.0
        [pool.cloud]
        launcher = "jarvis"
        environment = "env_1"
        repository = "https://example.com/repo"
        launch_tier = "haiku"
        cores = 4
        "#,
    )
    .unwrap()
}

/// The limits the cloud session's daemon schedules by, as `Daemon::start_cloud` derives them.
fn cloud_limits() -> Limits {
    let config = config();
    let manifest = Manifest::default();
    let machine = config.cloud_machine("cloud-session", &manifest).unwrap();
    let derived = derive_for_cloud(&CONTAINER, &machine);
    Limits::for_machine(&config, &machine, &manifest, &CONTAINER, &derived)
}

fn build(cores: u32) -> GrantRequest {
    GrantRequest {
        class: Class::Land,
        cores,
        resources: Vec::new(),
        memory_mb: None,
        shrinks: false,
        grows: false,
        cores_file: None,
        reserve: None,
        priority_ticket: None,
        urgency: None,
    }
}

#[test]
fn a_cloud_session_keeps_no_cores_back_for_tip_or_express_work() {
    let limits = cloud_limits();
    assert_eq!((limits.cores, limits.reserved), (4, 0));
    assert_eq!(limits.max_per_command(), 2);
}

#[test]
fn two_land_builds_in_a_container_run_at_once_on_two_cores_each() {
    let limits = cloud_limits();
    let per_build = limits.max_per_command();
    let mut ledger = Ledger::new(limits);
    ledger.enqueue(build(per_build), T0);
    ledger.enqueue(build(per_build), T0);
    let granted: Vec<u32> = ledger.step(T0).granted.iter().map(|g| g.cores).collect();
    assert_eq!(granted, [2, 2]);
}
