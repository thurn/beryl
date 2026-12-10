//! What `stuck::tip_waiting` files for platform and family waits.

use ignite_core::protocol::tickets::Status;
use ignite_core::traits::Clock;
use ignite_store::hub;

use super::tests::{all_tickets, start, ticket};

#[test]
fn a_tip_waiting_on_a_family_no_machine_runs_files_a_ticket_naming_it() {
    use super::filing::UPKEEP;
    use super::stuck;
    use ignite_core::config::Os;
    use ignite_core::ids::{CheckName, Commit, MachineId};
    use ignite_core::protocol::hub::TipWaiting;
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let filed = stuck::tip_waiting(
        &mut conn,
        UPKEEP,
        &TipWaiting {
            commit: Commit::new("abcd").unwrap(),
            machine: MachineId::new("m-1").unwrap(),
            platform: Os::Windows,
            checks: vec![CheckName::new("ignite-platform:wrap").unwrap()],
            waited_s: 0.0,
            unrunnable: vec!["ignite-platform".to_owned()],
        },
        clock.now(),
    )
    .unwrap();
    assert_eq!(filed.len(), 1);
    let filed = ticket(&conn, &filed[0].ticket);
    assert_eq!(filed.status, Status::Open);
    assert_eq!(filed.priority, 1);
    assert!(
        filed.title.contains("windows") && filed.title.contains("ignite-platform"),
        "{}",
        filed.title
    );
    assert!(filed.body.contains("families"), "{}", filed.body);
}

#[test]
fn upkeep_skips_waiting_tickets_for_an_off_platform() {
    use super::{filing::UPKEEP, stuck};
    use ignite_core::config::Os;
    use ignite_core::fleet::MachineState;
    use ignite_core::ids::{CheckName, Commit, MachineId};
    use ignite_core::protocol::hub::{MachineRegister, TipWaiting};

    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    hub::fleet::register(
        &conn,
        &MachineRegister {
            machine: MachineId::new("m-w").unwrap(),
            name: "cygnus".to_owned(),
            os: Os::Windows,
            cores: 4,
            memory_mb: 4096,
            families: Vec::new(),
            version: "abc1234".to_owned(),
        },
        clock.now(),
    )
    .unwrap();
    hub::fleet_settings::set_machine_state(
        &mut conn,
        "m-w",
        MachineState::Off,
        "operator",
        clock.now(),
    )
    .unwrap();

    clock.advance(60.0);
    let tip = Commit::new("abcd").unwrap();
    hub::tips::seen(&conn, tip.as_str(), clock.now()).unwrap();
    clock.advance(3_700.0);
    let waiting = TipWaiting {
        commit: tip,
        machine: MachineId::new("m-m").unwrap(),
        platform: Os::Windows,
        checks: vec![CheckName::new("app:smoke").unwrap()],
        waited_s: 3_700.0,
        unrunnable: Vec::new(),
    };

    assert!(
        stuck::tip_waiting(&mut conn, UPKEEP, &waiting, clock.now())
            .unwrap()
            .is_empty()
    );
    assert!(all_tickets(&conn, clock.now()).is_empty());
}

/// The 2026-12-03 cygnus loop: a Windows machine that was still storing results, or had gone
/// quiet, got a ticket for each tip that waited on it. Neither files one now. The facts the
/// ticket carried go to the hub log instead.
#[test]
fn a_slow_tip_on_a_working_machine_files_nothing_and_writes_the_log_line() {
    use super::filing::UPKEEP;
    use super::stuck::{self, TIP_SLOW_WAIT_SECONDS, TIP_WAIT_SECONDS};
    use ignite_core::config::Os;
    use ignite_core::ids::{CheckName, Commit, InputHash, MachineId, RecordId};
    use ignite_core::protocol::Outcome;
    use ignite_core::protocol::hub::{
        MachineRegister, NewResult, ResultCost, ResultKey, TipWaiting,
    };

    use super::platform_wait::PlatformWait;

    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let windows = MachineId::new("m-w").unwrap();
    hub::fleet::register(
        &conn,
        &MachineRegister {
            machine: windows.clone(),
            name: "cygnus".to_owned(),
            os: Os::Windows,
            cores: 4,
            memory_mb: 4096,
            families: vec!["platform".to_owned()],
            version: "v".to_owned(),
        },
        clock.now(),
    )
    .unwrap();
    let awaited: Vec<CheckName> = ["platform:one", "platform:two", "platform:three"]
        .into_iter()
        .map(|name| CheckName::new(name).unwrap())
        .collect();
    let report = |waited_s| TipWaiting {
        commit: Commit::new("abcd").unwrap(),
        machine: MachineId::new("m-m").unwrap(),
        platform: Os::Windows,
        checks: awaited.clone(),
        waited_s,
        unrunnable: Vec::new(),
    };
    hub::tips::seen(&conn, "abcd", clock.now()).unwrap();
    let mut elapsed = 0.0;
    for seq in 1..=12u64 {
        clock.advance(600.0);
        elapsed += 600.0;
        let result = NewResult {
            key: ResultKey {
                check: awaited[0].clone(),
                hash: InputHash::new(format!("{seq:064x}")).unwrap(),
                platform: Some(Os::Windows),
            },
            outcome: Outcome::Pass,
            machine: windows.clone(),
            record: RecordId(seq),
            output: None,
            cost: ResultCost::default(),
            areas: Vec::new(),
            stage: None,
        };
        hub::results::store(&mut conn, &[result], clock.now()).unwrap();
        if elapsed >= TIP_WAIT_SECONDS && elapsed % 1_800.0 == 0.0 {
            let filed =
                stuck::tip_waiting(&mut conn, UPKEEP, &report(elapsed), clock.now()).unwrap();
            assert!(filed.is_empty(), "{filed:?} at {elapsed}");
        }
    }
    assert!(elapsed >= TIP_SLOW_WAIT_SECONDS);
    assert!(all_tickets(&conn, clock.now()).is_empty());

    let machine = hub::fleet::machines(&conn).unwrap().remove(0);
    let line = PlatformWait::from(&report(elapsed))
        .machine_line(&conn, &machine, elapsed, clock.now())
        .unwrap();
    for part in [
        "tip abcd has waited 120 minutes",
        "past the slow-wait bound",
        "machine cygnus (m-w)",
        "3 awaited checks remain",
        "7.0/hour",
    ] {
        assert!(line.contains(part), "{part}: {line}");
    }
}

/// A tip can wait on tens of thousands of checks. The ticket keeps every family listing and at
/// most `STORED_CHECKS` other names, but still counts them all.
#[test]
fn a_stored_wait_keeps_its_listings_and_a_bounded_number_of_checks() {
    use super::platform_wait::{PlatformWait, STORED_CHECKS};
    use ignite_core::config::Os;
    use ignite_core::ids::{CheckName, Commit, MachineId};
    use ignite_core::protocol::hub::TipWaiting;

    let mut checks: Vec<CheckName> = (0..STORED_CHECKS + 50)
        .map(|n| CheckName::new(format!("ui:shot-{n:05}")).unwrap())
        .collect();
    checks.push(CheckName::new("zz:listing").unwrap());
    let report = TipWaiting {
        commit: Commit::new("abcd").unwrap(),
        machine: MachineId::new("m-1").unwrap(),
        platform: Os::Windows,
        checks,
        waited_s: 0.0,
        unrunnable: Vec::new(),
    };
    let stored = PlatformWait::from(&report).stored();
    let value = serde_json::to_value(&stored).unwrap();
    let names = value["checks"].as_array().unwrap();
    assert_eq!(names.len(), STORED_CHECKS + 1);
    assert!(names.iter().any(|name| name == "zz:listing"));
    assert_eq!(stored.remaining(), STORED_CHECKS + 51);
    // Reading it back keeps the count.
    let read: PlatformWait = serde_json::from_value(value).unwrap();
    assert_eq!(read.remaining(), STORED_CHECKS + 51);
}

/// A stored wait that names only some of its checks counts a result for any other check of the
/// platform as the machine's progress, so its ticket can still clear.
#[test]
fn a_partial_stored_wait_counts_any_platform_result_as_progress() {
    use super::platform_wait::{PlatformWait, STORED_CHECKS};
    use ignite_core::config::Os;
    use ignite_core::ids::{CheckName, Commit, InputHash, MachineId, RecordId};
    use ignite_core::protocol::Outcome;
    use ignite_core::protocol::hub::{
        MachineRegister, NewResult, ResultCost, ResultKey, TipWaiting,
    };

    let clock = start();
    let conn = hub::open_in_memory().unwrap();
    let windows = MachineId::new("m-w").unwrap();
    hub::fleet::register(
        &conn,
        &MachineRegister {
            machine: windows.clone(),
            name: "cygnus".to_owned(),
            os: Os::Windows,
            cores: 4,
            memory_mb: 4096,
            families: vec!["ui".to_owned()],
            version: "v".to_owned(),
        },
        clock.now(),
    )
    .unwrap();
    let report = |count: usize| TipWaiting {
        commit: Commit::new("abcd").unwrap(),
        machine: MachineId::new("m-m").unwrap(),
        platform: Os::Windows,
        checks: (0..count)
            .map(|n| CheckName::new(format!("ui:shot-{n:05}")).unwrap())
            .collect(),
        waited_s: 0.0,
        unrunnable: Vec::new(),
    };
    // The last check sorts after every stored name.
    let mut conn = conn;
    hub::results::store(
        &mut conn,
        &[NewResult {
            key: ResultKey {
                check: CheckName::new(format!("ui:shot-{:05}", STORED_CHECKS + 9)).unwrap(),
                hash: InputHash::new("1".repeat(64)).unwrap(),
                platform: Some(Os::Windows),
            },
            outcome: Outcome::Pass,
            machine: windows,
            record: RecordId(1),
            output: None,
            cost: ResultCost::default(),
            areas: Vec::new(),
            stage: None,
        }],
        clock.now(),
    )
    .unwrap();
    let machines = hub::fleet::machines(&conn).unwrap();
    let partial = PlatformWait::from(&report(STORED_CHECKS + 10)).stored();
    let found = partial.working_machine(&conn, machines.iter(), clock.now());
    assert!(found.unwrap().is_some());
    // A complete wait still asks for one of its own checks.
    let whole = PlatformWait::from(&report(STORED_CHECKS)).stored();
    let found = whole.working_machine(&conn, machines.iter(), clock.now());
    assert!(found.unwrap().is_none());
}
