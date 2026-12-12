use std::sync::mpsc;

use ignite_core::capacity::BYTES_PER_GB;
use ignite_core::fleet::{Auto, FleetNotice, TreeSettings, TreeSpace};
use ignite_os::system::DiskSpace;

use super::*;

#[test]
fn slots_use_the_configured_space_or_the_tree_volume_and_round_down() {
    let volume = Some(DiskSpace {
        total: 399 * BYTES_PER_GB + 4,
        available: 15,
    });
    let mut settings = TreeSettings {
        tree_ceiling_gb: 100,
        tree_space_gb: Some(TreeSpace::Automatic(Auto::Auto)),
        ..TreeSettings::default()
    };
    assert_eq!(slot_count(&settings, volume), 3);
    settings.tree_space_gb = Some(TreeSpace::Gigabytes(205));
    assert_eq!(slot_count(&settings, volume), 2);
    settings.tree_space_gb = Some(TreeSpace::Gigabytes(30));
    assert_eq!(slot_count(&settings, volume), 1);
}

fn set_slot_budget(f: &Fixture, slots: u32) {
    crate::fleet_notice::write(
        &f.trees.lock().db,
        &FleetNotice {
            trees: TreeSettings {
                tree_ceiling_gb: 100,
                tree_space_gb: Some(TreeSpace::Gigabytes(100 * slots)),
                ..TreeSettings::default()
            },
            ..FleetNotice::default()
        },
    )
    .unwrap();
}

#[test]
fn a_cold_tip_build_gets_a_slot_when_ticket_builds_are_at_their_limit() {
    let f = Fixture::with_landing(3, 2, 1);
    set_slot_budget(&f, 3);
    let first = f.lease("T.1", false);
    let second = f.lease("T.2", false);
    let third = f.lease("T.3", false);
    assert_eq!(f.trees.build_slots().free, 3);
    assert_eq!(
        f.trees.dispatch_pressure(0, 0, None).build_slots_free,
        2,
        "empty leases do not occupy a slot"
    );
    let first_slot = f
        .trees
        .take_build_slot(&first.tree, &[], true)
        .unwrap()
        .unwrap();
    write(&first.path, "out/compiled", "first");
    drop(first_slot);
    let guard = f
        .trees
        .take_build_slot(&second.tree, &[], true)
        .unwrap()
        .unwrap();
    let pressure = f.trees.dispatch_pressure(0, 0, None);
    assert_eq!(pressure.build_slots_free, 0);
    assert_eq!(
        pressure.slot_holders,
        ["T.1".parse().unwrap(), "T.2".parse().unwrap()].into()
    );
    assert!(
        f.trees
            .take_build_slot(&third.tree, &[], true)
            .unwrap()
            .is_none()
    );
    assert!(
        f.trees
            .take_build_slot(&third.tree, &[], false)
            .unwrap()
            .is_none(),
        "seeding uses the same ordinary limit"
    );

    let tip = f
        .trees
        .lease_landing("tip verification", &f.tip())
        .unwrap()
        .unwrap();
    assert!(!tip.path.join("out").exists());
    let tip_slot = f
        .trees
        .take_build_slot(&tip.tree, &[], true)
        .unwrap()
        .expect("the cold tip build can take the reserved slot");
    write(&tip.path, "out/compiled", "tip");
    assert_eq!(f.trees.build_directories().unwrap().len(), 3);
    let other = f
        .trees
        .lease_landing("another tip family", &f.tip())
        .unwrap()
        .unwrap();
    assert!(
        f.trees
            .take_build_slot(&other.tree, &[], true)
            .unwrap()
            .is_none(),
        "tip builds also respect the volume limit"
    );
    assert_eq!(
        fs::read_to_string(first.path.join("out/compiled")).unwrap(),
        "first"
    );
    assert!(
        f.trees
            .take_build_slot(&first.tree, &[], true)
            .unwrap()
            .is_some(),
        "a ticket can keep building in the slot it already occupies"
    );
    drop(guard);

    // A build that wrote no output returns its reservation even while tip holds its slot.
    let pressure = f.trees.dispatch_pressure(0, 0, None);
    assert_eq!(pressure.build_slots_free, 1);
    assert_eq!(pressure.slot_holders, ["T.1".parse().unwrap()].into());
    assert!(
        f.trees
            .take_build_slot(&third.tree, &[], true)
            .unwrap()
            .is_some()
    );
    drop(tip_slot);
}

#[test]
fn a_one_slot_machine_shares_the_slot_between_ticket_and_tip_builds() {
    let f = Fixture::new(1, 1);
    set_slot_budget(&f, 1);
    let ticket = f.lease("T.1", false);
    let tip = f
        .trees
        .lease_landing("tip verification", &f.tip())
        .unwrap()
        .unwrap();
    let slot = f
        .trees
        .take_build_slot(&ticket.tree, &[], true)
        .unwrap()
        .expect("ticket builds still run on a one-slot machine");
    write(&ticket.path, "out/compiled", "ticket");
    drop(slot);
    assert!(
        f.trees
            .take_build_slot(&tip.tree, &[], true)
            .unwrap()
            .is_none()
    );
    assert!(ticket.path.join("out/compiled").is_file());
    store::release(
        &f.trees.lock().db,
        ticket.tree.as_str(),
        Some(f.tip().as_str()),
        &f.trees.now(),
    )
    .unwrap();
    let _tip_slot = f
        .trees
        .take_build_slot(&tip.tree, &[], true)
        .unwrap()
        .unwrap();
    assert_eq!(f.trees.build_directories().unwrap().len(), 1);
    assert!(!ticket.path.join("out").exists());
}

#[test]
fn idle_work_keeps_the_warm_reserved_slot_available_to_tip() {
    let f = Fixture::with_landing(1, 2, 1);
    set_slot_budget(&f, 2);
    let ticket = f.lease("T.1", false);
    write(&ticket.path, "out/compiled", "ticket");
    let warm = f.trees.lease_landing("tip", &f.tip()).unwrap().unwrap();
    write(&warm.path, "out/compiled", "tip");
    f.trees.release_landing(&warm.tree, Some(&f.tip())).unwrap();

    let idle = f
        .trees
        .lease_spare_landing(crate::idle::LANDING_HOLDER, &f.tip())
        .unwrap()
        .unwrap();
    assert_ne!(idle.tree, warm.tree);
    assert!(
        f.trees
            .take_build_slot(&idle.tree, &[], true)
            .unwrap()
            .is_none()
    );
    assert!(warm.path.join("out/compiled").is_file());
    assert_eq!(
        f.trees
            .lease_landing("tip", &f.tip())
            .unwrap()
            .unwrap()
            .tree,
        warm.tree
    );
}

#[test]
fn admission_clears_the_oldest_free_tree_and_prefers_an_empty_slot() {
    let f = Fixture::new(4, 1);
    let leases: Vec<_> = (1..=4)
        .map(|i| {
            f.clock.advance(1.0);
            f.lease(&format!("T.{i}"), false)
        })
        .collect();
    for lease in &leases[..3] {
        write(&lease.path, "out/compiled", "build");
        f.clock.advance(1.0);
        store::release(
            &f.trees.lock().db,
            lease.tree.as_str(),
            Some(f.tip().as_str()),
            &f.trees.now(),
        )
        .unwrap();
    }
    let cold = &leases[3].tree;
    let empty = f.trees.take_slot(cold, &[], true, 5).unwrap().unwrap();
    assert!(
        leases[..3]
            .iter()
            .all(|lease| lease.path.join("out/compiled").is_file())
    );
    drop(empty);

    assert!(f.trees.take_slot(cold, &[], true, 4).unwrap().is_some());
    let oldest = &leases[0];
    assert!(!oldest.path.join("out").exists());
    assert_eq!(f.trees.row(&oldest.tree).unwrap().built_commit, None);
    assert!(
        leases[1..3]
            .iter()
            .all(|lease| lease.path.join("out/compiled").is_file())
    );
}

#[test]
fn an_over_ceiling_tree_keeps_its_outputs_while_a_command_is_using_them() {
    let f = Fixture::new(1, 1);
    let lease = f.lease("T.1", false);
    let output = lease.path.join("out/compiled");
    write(&lease.path, "out/compiled", "over the ceiling");
    let command = command_lock(&lease.path).unwrap();
    command.lock_shared().unwrap();
    let (waiting, reached) = mpsc::sync_channel(0);
    let trees = &f.trees;
    let task = std::thread::scope(|scope| {
        let build = scope.spawn(move || {
            let waiting = std::cell::RefCell::new(Some(waiting));
            let attempts = std::cell::Cell::new(0);
            trees.prepare_build(&lease.tree, 10, &|| {
                // Notify after at least one failed attempt to take the lock.
                attempts.set(attempts.get() + 1);
                if attempts.get() == 2
                    && let Some(waiting) = waiting.borrow_mut().take()
                {
                    let _ = waiting.send(());
                }
                false
            })
        });
        let observed_wait = reached.recv_timeout(Duration::from_secs(15));
        let kept = output.is_file();
        drop(reached);
        drop(command);
        let result = build.join().unwrap();
        observed_wait.unwrap();
        assert!(kept);
        result
    });
    task.unwrap();
    assert!(!output.exists());
    assert!(f.trees.last_disk_cleanup_at().is_some());
    assert!(
        f.trees
            .last_build_cleanup()
            .unwrap()
            .contains("build directories")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn a_command_started_directly_in_the_tree_keeps_its_build_outputs() {
    use std::io::{BufRead as _, BufReader};
    use std::process::Stdio;

    let f = Fixture::new(1, 1);
    let lease = f.lease("T.1", false);
    let output = lease.path.join("out/compiled");
    write(&lease.path, "out/compiled", "over the ceiling");
    let mut command = Command::new("/bin/sh")
        .args(["-c", "printf 'ready\n'; read line"])
        .current_dir(&lease.path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut ready = String::new();
    BufReader::new(command.stdout.take().unwrap())
        .read_line(&mut ready)
        .unwrap();
    assert_eq!(ready.trim(), "ready");
    let steps = crate::steps::Steps::new(f.clock.clone());
    let idle = steps.begin(
        crate::steps::Kind::Verb("idle-job".to_owned()),
        crate::steps::Work::default(),
    );
    let (waiting, reached) = mpsc::sync_channel(1);
    std::thread::scope(|scope| {
        let trees = &f.trees;
        let activity = &idle;
        let build = scope.spawn(move || {
            let _entered = activity.enter();
            let attempts = std::cell::Cell::new(0);
            trees.prepare_build(&lease.tree, 10, &|| {
                attempts.set(attempts.get() + 1);
                if attempts.get() == 2 {
                    let _ = waiting.send(());
                }
                false
            })
        });
        let observed_wait = reached.recv_timeout(Duration::from_secs(15));
        let kept = output.is_file();
        let owner = idle.view().waiting_for;
        let pid = command.id();
        drop(command.stdin.take());
        command.wait().unwrap();
        let result = build.join().unwrap();
        observed_wait.unwrap();
        assert!(kept);
        assert!(owner.unwrap().contains(&format!("PID {pid}")));
        result.unwrap();
    });
    assert!(!output.exists());
}

#[test]
fn admission_evicts_free_ticket_trees_before_older_landing_trees() {
    let f = Fixture::with_landing(2, 2, 1);
    set_slot_budget(&f, 3);

    // Populate both landing trees and release landing-1 first so its last_used is older than
    // the ticket tree's, while landing-2 stays leased so all three slots are occupied.
    f.clock.advance(1.0);
    let landing = f.trees.lease_landing("tip", &f.tip()).unwrap().unwrap();
    write(&landing.path, "out/compiled", "landing-1");
    let landing2 = f.trees.lease_landing("tip-2", &f.tip()).unwrap().unwrap();
    write(&landing2.path, "out/compiled", "landing-2");
    assert_ne!(landing.tree, landing2.tree);
    f.trees
        .release_landing(&landing.tree, Some(&f.tip()))
        .unwrap();

    f.clock.advance(10.0);
    let ticket = f.lease("T.1", false);
    write(&ticket.path, "out/compiled", "ticket-1");
    let newcomer = f.lease("T.2", false);
    assert_ne!(ticket.tree, newcomer.tree);
    store::release(
        &f.trees.lock().db,
        ticket.tree.as_str(),
        Some(f.tip().as_str()),
        &f.trees.now(),
    )
    .unwrap();

    // A new ticket tree needs a slot while ordinary_count (1) < ordinary_limit (2) and must
    // evict the free ticket tree, keeping landing-1 warm.
    f.clock.advance(10.0);
    let _slot = f
        .trees
        .take_build_slot(&newcomer.tree, &[], true)
        .unwrap()
        .expect("free ticket tree should be reclaimed");
    assert!(!ticket.path.join("out").exists());
    assert!(
        landing.path.join("out/compiled").is_file(),
        "warm landing tree should stay intact when a free ticket tree can be reclaimed"
    );
}

#[test]
fn an_unheld_leased_ticket_tree_is_reclaimed_for_a_build_slot() {
    let f = Fixture::with_landing(3, 1, 1);
    set_slot_budget(&f, 3);

    // Fill the two ordinary slots: one real lease and one leaked `leased` row with no ticket
    // and no session, both with build outputs on disk.
    let active = f.lease("T.1", false);
    write(&active.path, "out/compiled", "active");
    let leaked_id = id("tree-02");
    let mut leaked = f.trees.row(&leaked_id).unwrap();
    write(Path::new(&leaked.path), "out/compiled", "stale");
    leaked.state = store::State::Leased.as_str().to_owned();
    leaked.ticket = None;
    leaked.session = None;
    leaked.branch = None;
    leaked.leased_at = Some(f.trees.now());
    store::upsert(&f.trees.lock().db, &leaked).unwrap();

    let newcomer = f.lease("T.2", false);
    assert_ne!(newcomer.tree, active.tree);
    assert_ne!(newcomer.tree, leaked_id);
    assert_eq!(
        f.trees.dispatch_pressure(0, 0, None).build_slots_free,
        1,
        "an unheld leased ticket tree counts as reclaimable"
    );

    let _slot = f
        .trees
        .take_build_slot(&newcomer.tree, &[], true)
        .unwrap()
        .expect("unheld leased ticket tree should be reclaimed for a build slot");
    assert!(!Path::new(&leaked.path).join("out").exists());
    let healed = f.trees.row(&leaked_id).unwrap();
    assert_eq!(healed.state, "free");
    assert_eq!(healed.leased_at, None);
    assert!(active.path.join("out/compiled").is_file());
}

/// `f` with its trees, landing trees and leases kept, queueing their tree events from now on in
/// the daemon outbox, as a daemon's trees do.
pub(super) fn recording(mut f: Fixture) -> Fixture {
    let placeholder = Trees::new(
        f.trees.config().clone(),
        open_in_memory().unwrap(),
        f.clock.clone(),
        f.builds.clone(),
    );
    f.trees = std::mem::replace(&mut f.trees, placeholder).with_tree_records(
        ignite_core::ids::MachineId::new("test-host").unwrap(),
        "test-version".to_owned(),
        None,
    );
    f
}

/// The tree and family of each `clean` record the trees sent the hub.
pub(super) fn cleans(f: &Fixture) -> Vec<(Option<TreeId>, Option<String>)> {
    let hub = ignite_core::fakes::FakeHub::default();
    crate::outbox::flush(&f.trees.lock().db, &hub).unwrap();
    hub.stored_records()
        .into_iter()
        .filter(|record| record.verb == "clean")
        .map(|record| (record.tree, record.family))
        .collect()
}

/// In November 2026 an incident commander freed build slots by deleting the output directories
/// of leased trees by hand, and broke a test running in one of them. `ignite trees evict`
/// refuses a tree whose command lock a running command holds, and frees the slot of an idle one.
/// The eviction is recorded as a `clean` tree event: the tree's next build compiles every crate
/// from nothing, and without the record the `long-builds` finding could name no cause for it.
#[test]
fn evicting_refuses_a_tree_with_a_running_command_and_frees_an_idle_trees_slot() {
    let f = recording(Fixture::new(2, 1));
    set_slot_budget(&f, 3);
    let busy = f.lease("T.1", false);
    let idle = f.lease("T.2", false);
    for lease in [&busy, &idle] {
        drop(
            f.trees
                .take_build_slot(&lease.tree, &[], true)
                .unwrap()
                .unwrap(),
        );
        write(&lease.path, "out/compiled", "built");
    }
    let free = f.trees.build_slots().free;

    let command = command_lock(&busy.path).unwrap();
    command.lock_shared().unwrap();
    let refused = f.trees.evict(&busy.tree, false).unwrap_err();
    assert!(matches!(refused, Error::Conflict(_)), "{refused}");
    assert!(busy.path.join("out/compiled").is_file());
    drop(command);

    let evicted = f.trees.evict(&idle.tree, false).unwrap();
    assert_eq!(evicted.ticket.as_deref(), Some("T.2"));
    assert!(!idle.path.join("out").exists());
    assert_eq!(f.trees.row(&idle.tree).unwrap().built_commit, None);
    assert_eq!(f.trees.build_slots().free, free + 1);
    assert_eq!(f.trees.row(&idle.tree).unwrap().state, "leased");
    assert_eq!(
        cleans(&f),
        [(
            Some(idle.tree.clone()),
            Some("build directories by request".to_owned())
        )]
    );
}

/// On 2026-11-27 two trees stayed leased for three days to tickets that the hub had deleted, and
/// each kept about 20 GB of build output and one of the machine's build slots. A tree leased to
/// a ticket the hub does not know has its work saved, and then its build slot is reclaimed like
/// an unheld lease's when another tree needs one.
#[test]
fn a_tree_leased_to_a_ticket_the_hub_lacks_is_saved_and_reclaimed_for_a_build_slot() {
    let f = Fixture::with_landing(3, 1, 1);
    set_slot_budget(&f, 3);
    let active = f.lease("T.1", false);
    write(&active.path, "out/compiled", "active");
    let gone = f.lease("T.2", false);
    write(&gone.path, "out/compiled", "stale");
    write(&gone.path, "notes.txt", "unfinished");

    let newcomer = f.lease("T.3", false);
    assert!(
        f.trees
            .take_build_slot(&newcomer.tree, &[], true)
            .unwrap()
            .is_none(),
        "a leased tree with a ticket is not reclaimable while the hub knows the ticket"
    );

    // A hub that cannot be asked proves nothing.
    let unreachable = |_: &TicketId| Err(Error::Unreachable("hub".to_owned()));
    assert!(f.trees.reap_vanished(&unreachable).is_empty());

    let known = |ticket: &TicketId| Ok(ticket.as_str() != "T.2");
    let reaped = f.trees.reap_vanished(&known);
    assert_eq!(reaped.len(), 1);
    assert_eq!(reaped[0].0, gone.tree);
    assert!(
        reaped[0]
            .1
            .uncommitted
            .iter()
            .any(|path| path.contains("notes.txt"))
    );

    let _slot = f
        .trees
        .take_build_slot(&newcomer.tree, &[], true)
        .unwrap()
        .expect("a tree leased to a missing ticket should be reclaimed for a build slot");
    assert!(!gone.path.join("out").exists());
    assert_eq!(f.trees.row(&gone.tree).unwrap().state, "free");
    assert!(active.path.join("out/compiled").is_file());
}

#[test]
fn a_busy_tree_under_the_hard_ceiling_defers_cleanup_until_idle() {
    let f = Fixture::new(1, 1);
    let lease = f.lease("T.1", false);
    let output = lease.path.join("out/compiled");
    // 14 bytes is above the 10-byte soft ceiling and within the 15-byte hard ceiling.
    write(&lease.path, "out/compiled", "fourteen bytes");
    let command = command_lock(&lease.path).unwrap();
    command.lock_shared().unwrap();

    f.trees
        .prepare_build_with_headroom(&lease.tree, 10, true, disk::Size::Logical, &|| false)
        .unwrap();
    assert!(
        output.is_file(),
        "cleanup should be deferred while another command holds the shared lock"
    );
    assert!(f.trees.last_disk_cleanup_at().is_none());

    drop(command);
    // Another test in this process may have forked while `command` was open and not yet
    // finished `exec` to close the inherited descriptor; wait for that OS lock to clear.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while crate::trees::slots::try_exclusive(&lease.path)
        .unwrap()
        .is_none()
    {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    f.trees
        .prepare_build_with_headroom(&lease.tree, 10, true, disk::Size::Logical, &|| false)
        .unwrap();
    assert!(
        !output.exists(),
        "once the tree is idle, the next build cleans it immediately"
    );
    assert!(f.trees.last_disk_cleanup_at().is_some());
}

#[test]
fn a_tree_that_stays_busy_is_cleaned_once_the_deferral_runs_out() {
    let f = Fixture::new(1, 1);
    let lease = f.lease("T.1", false);
    let output = lease.path.join("out/compiled");
    write(&lease.path, "out/compiled", "fourteen bytes");
    let command = command_lock(&lease.path).unwrap();
    command.lock_shared().unwrap();
    let prepare = |stopped: &dyn Fn() -> bool| {
        f.trees
            .prepare_build_with_headroom(&lease.tree, 10, true, disk::Size::Logical, stopped)
    };
    prepare(&|| false).unwrap();
    f.clock.advance(9.0 * 60.0);
    prepare(&|| false).unwrap();
    assert!(output.is_file(), "a busy tree may put off cleanup briefly");

    f.clock.advance(2.0 * 60.0);
    let (waiting, reached) = mpsc::sync_channel(0);
    std::thread::scope(|scope| {
        let build = scope.spawn(move || {
            let waiting = std::cell::RefCell::new(Some(waiting));
            prepare(&|| {
                if let Some(waiting) = waiting.borrow_mut().take() {
                    let _ = waiting.send(());
                }
                false
            })
        });
        reached.recv_timeout(Duration::from_secs(15)).unwrap();
        assert!(output.is_file());
        drop(command);
        build.join().unwrap().unwrap();
    });
    assert!(
        !output.exists(),
        "after ten minutes over the ceiling, a build waits for the busy tree and cleans it"
    );
}

#[test]
fn a_busy_tree_waits_for_cleanup_when_the_volume_lacks_headroom() {
    let f = Fixture::new(1, 1);
    let lease = f.lease("T.1", false);
    let output = lease.path.join("out/compiled");
    // Within the 15-byte hard ceiling, but low volume headroom forces cleanup to wait.
    write(&lease.path, "out/compiled", "fourteen bytes");
    let command = command_lock(&lease.path).unwrap();
    command.lock_shared().unwrap();
    let (waiting, reached) = mpsc::sync_channel(0);
    let trees = &f.trees;
    let task = std::thread::scope(|scope| {
        let build = scope.spawn(move || {
            let waiting = std::cell::RefCell::new(Some(waiting));
            let attempts = std::cell::Cell::new(0);
            trees.prepare_build_with_headroom(&lease.tree, 10, false, disk::Size::Logical, &|| {
                attempts.set(attempts.get() + 1);
                if attempts.get() == 2
                    && let Some(waiting) = waiting.borrow_mut().take()
                {
                    let _ = waiting.send(());
                }
                false
            })
        });
        let observed_wait = reached.recv_timeout(Duration::from_secs(15));
        let kept = output.is_file();
        drop(reached);
        drop(command);
        let result = build.join().unwrap();
        observed_wait.unwrap();
        assert!(kept);
        result
    });
    task.unwrap();
    assert!(!output.exists());
}

#[test]
fn the_hub_gets_the_creation_and_ceiling_cleanup_for_the_same_tree() {
    let mut f = Fixture::new(0, 1);
    let mut config = f.trees.config().clone();
    config.ticket_tree_ceiling = 1;
    let machine = ignite_core::ids::MachineId::new("test-host").unwrap();
    f.trees = Trees::new(
        config,
        open_in_memory().unwrap(),
        f.clock.clone(),
        f.builds.clone(),
    )
    .with_tree_records(machine.clone(), "test-version".to_owned(), None);
    let lease = f.lease("T.1", false);
    write(&lease.path, "out/compiled", "fourteen bytes");
    f.trees
        .prepare_build_with_headroom(&lease.tree, 10, true, disk::Size::Logical, &|| false)
        .unwrap();

    let hub = ignite_core::fakes::FakeHub::default();
    crate::outbox::flush(&f.trees.lock().db, &hub).unwrap();
    let records = hub.stored_records();
    assert_eq!(records.len(), 2);
    assert!(
        records.iter().all(|record| {
            record.machine == machine && record.tree.as_ref() == Some(&lease.tree)
        })
    );
    assert_eq!(records[0].verb, "tree-create");
    assert_eq!(records[1].verb, "clean");
    assert_eq!(records[1].family.as_deref(), Some("build directories"));
    assert_eq!(records[1].bytes_freed, Some(14));
}

#[test]
fn prepare_build_preserves_built_commit_until_a_destructive_cleanup_pass() {
    let f = Fixture::new(1, 1);
    let lease = f.lease("T.1", false);
    let profile = lease.path.join("out/debug");
    write(&profile, ".fingerprint/pkg-aaaa/lib-pkg", "1234567890");
    write(&profile, "deps/libpkg-aaaa.rlib", &"x".repeat(100));
    for cache in ["first-aaaa", "second-bbbb"] {
        write(
            &profile,
            &format!("incremental/{cache}/s-session/query-cache.bin"),
            &"x".repeat(50),
        );
    }
    store::release(
        &f.trees.lock().db,
        lease.tree.as_str(),
        Some(f.tip().as_str()),
        &f.trees.now(),
    )
    .unwrap();

    // One cache brings 210 bytes below the routine ceiling of 180. Under pressure,
    // the other cache must go to bring 160 bytes below the pressure target of 120.
    for (has_headroom, ceiling, remaining) in [(true, 180, 160), (false, 150, 110)] {
        f.trees
            .prepare_build_with_headroom(
                &lease.tree,
                ceiling,
                has_headroom,
                disk::Size::Logical,
                &|| false,
            )
            .unwrap();
        assert_eq!(
            disk::Size::Logical
                .measure(&[lease.path.join("out")])
                .unwrap(),
            remaining
        );
        assert!(profile.join("deps/libpkg-aaaa.rlib").is_file());
        assert_eq!(
            f.trees.row(&lease.tree).unwrap().built_commit.as_deref(),
            Some(f.tip().as_str())
        );
    }

    // 110 bytes against a 50-byte ceiling: deleting the profile is required,
    // which invalidates the cached `built_commit`.
    f.trees
        .prepare_build_with_headroom(&lease.tree, 50, true, disk::Size::Logical, &|| false)
        .unwrap();
    assert!(!profile.exists());
    assert_eq!(f.trees.row(&lease.tree).unwrap().built_commit, None);
}
