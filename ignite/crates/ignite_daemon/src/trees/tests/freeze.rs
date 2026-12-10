//! Build slots during an emergency (`trees/slots/freeze.rs`): a ticket the emergency lets land
//! takes a slot at once from the trees of tickets the freeze refuses, or from an idle prebuild.

use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};

use ignite_core::fleet::{FleetNotice, TreeSettings, TreeSpace};
use ignite_core::ids::MachineId;
use ignite_core::protocol::Usage;
use ignite_core::protocol::emergency::{Allowance, Emergency, EmergencyScope};
use ignite_core::traits::{BuildResult, Builds};

use super::*;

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

/// A landings freeze declared on the justiciar's ticket `TJUS1`, which lets `FIX` land.
fn freeze(f: &Fixture) {
    let now = f.clock.now();
    crate::emergency::keep_in(
        &f.trees.lock().db,
        &Emergency {
            ticket: TicketId::new("TJUS1").unwrap(),
            session: SessionId::new("local_j").unwrap(),
            machine: MachineId::new("m-1").unwrap(),
            declared_at: now,
            renewed_at: now,
            scope: EmergencyScope::Landings,
            allowed: vec![Allowance {
                ticket: TicketId::new("FIX").unwrap(),
                verb: None,
            }],
            until_master_holds: None,
        },
    );
}

/// Leases a tree to `ticket` with build output in it, used last at `last_used`, and records
/// whether the freeze refused its landing.
fn built_lease(f: &Fixture, ticket: &str, last_used: &str, refused: bool) -> TreeLease {
    let lease = f.lease(ticket, false);
    write(&lease.path, "out/compiled", ticket);
    let mut row = f.trees.row(&lease.tree).unwrap();
    row.last_used = Some(last_used.to_owned());
    row.landing_refused_by_freeze = refused;
    store::upsert(&f.trees.lock().db, &row).unwrap();
    lease
}

/// On 2026-12-09 the justiciar's fix for the failing tip check waited more than 40 minutes for
/// a build slot while leased trees whose tickets the freeze refused to land held every slot.
/// Without an emergency, or for a ticket it does not let land, nothing changes: the build waits.
/// For a ticket it lets land, the least recently used refused tree loses its build output at
/// once, keeps its lease, and its ticket is told. The deletion is recorded as a `clean` tree
/// event, so the refused tree's next cold build has a recorded cause.
#[test]
fn a_ticket_the_freeze_lets_land_evicts_a_refused_tree_for_a_slot() {
    let f = super::slots::recording(Fixture::new(4, 1));
    set_slot_budget(&f, 3);
    let told = Arc::new(Mutex::new(Vec::new()));
    let notes = told.clone();
    f.trees.on_freeze_eviction(Arc::new(move |ticket, text| {
        notes.lock().unwrap().push((ticket.to_string(), text));
    }));
    let newer = built_lease(&f, "T.1", "2026-11-18T00:00:02.000Z", true);
    let older = built_lease(&f, "T.2", "2026-11-18T00:00:01.000Z", true);
    let tip = f
        .trees
        .lease_landing("tip verification", &f.tip())
        .unwrap()
        .unwrap();
    write(&tip.path, "out/compiled", "tip");
    let fix = f.lease("FIX", false);

    assert!(
        f.trees
            .take_build_slot(&fix.tree, &[], true)
            .unwrap()
            .is_none(),
        "without an emergency the fix waits as before"
    );
    let other = f.lease("OTHER", false);
    freeze(&f);
    assert!(
        f.trees
            .take_build_slot(&other.tree, &[], true)
            .unwrap()
            .is_none(),
        "a ticket the freeze refuses gets no priority"
    );
    assert!(older.path.join("out/compiled").is_file());

    let slot = f.trees.take_build_slot(&fix.tree, &[], true).unwrap();
    assert!(slot.is_some(), "the fix gets a slot at once");
    assert!(!older.path.join("out").exists());
    assert!(newer.path.join("out/compiled").is_file());
    assert!(tip.path.join("out/compiled").is_file());
    let row = f.trees.row(&older.tree).unwrap();
    assert_eq!(row.state, "leased");
    assert_eq!(row.built_commit, None);
    let told = told.lock().unwrap();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].0, "T.2");
    assert!(told[0].1.contains("FIX"), "{}", told[0].1);
    assert_eq!(
        super::slots::cleans(&f),
        [(
            Some(older.tree.clone()),
            Some("build directories for an emergency landing".to_owned())
        )]
    );
}

/// A build that writes output into its tree, then waits until its work is asked to stop.
struct StoppableBuild {
    trees_dir: PathBuf,
    started: Mutex<Sender<()>>,
}

impl Builds for StoppableBuild {
    fn ensure(&self, tree: &TreeId, _: &str, _: &[String]) -> BuildResult {
        write(&self.trees_dir.join(tree.as_str()), "out/compiled", "guess");
        self.started.lock().unwrap().send(()).unwrap();
        let activity = crate::steps::current().unwrap();
        while !activity.wait_stop_requested(Duration::from_secs(60)) {}
        BuildResult::Failed {
            output: PathBuf::new(),
            usage: Usage::default(),
        }
    }
}

/// When no refused tree can be cleared, a ticket the freeze lets land asks the idle prebuild to
/// stop. The prebuild ends and frees its tree, whose slot the next try takes. The prebuild once
/// never said it had finished, so a stop always waited out its full minute and failed.
#[test]
fn a_ticket_the_freeze_lets_land_stops_an_idle_prebuild_for_its_slot() {
    let mut f = Fixture::new(4, 1);
    set_slot_budget(&f, 3);
    let (started, build_started) = channel();
    Arc::get_mut(&mut f.trees.inner).unwrap().builds = Arc::new(StoppableBuild {
        trees_dir: f.repo.join(".worktrees"),
        started: Mutex::new(started),
    });
    built_lease(&f, "T.1", "2026-11-18T00:00:01.000Z", false);
    built_lease(&f, "T.2", "2026-11-18T00:00:02.000Z", false);
    let prebuild = f.trees.start_idle_prebuild(&f.tip()).unwrap().unwrap();
    build_started.recv().unwrap();
    let fix = f.lease("FIX", false);
    freeze(&f);

    assert!(
        f.trees
            .take_build_slot(&fix.tree, &[], true)
            .unwrap()
            .is_none(),
        "the prebuild's tree is not free until the prebuild ends"
    );
    prebuild.join().unwrap().unwrap();
    assert!(
        f.trees
            .take_build_slot(&fix.tree, &[], true)
            .unwrap()
            .is_some()
    );
}

/// Stopping an idle prebuild returns as soon as it ends.
#[test]
fn stopping_an_idle_prebuild_waits_only_until_it_ends() {
    let mut f = Fixture::new(1, 1);
    let (started, build_started) = channel();
    Arc::get_mut(&mut f.trees.inner).unwrap().builds = Arc::new(StoppableBuild {
        trees_dir: f.repo.join(".worktrees"),
        started: Mutex::new(started),
    });
    let prebuild = f.trees.start_idle_prebuild(&f.tip()).unwrap().unwrap();
    build_started.recv().unwrap();
    let tree = id("tree-01");
    f.trees.stop_work(&tree).unwrap();
    prebuild.join().unwrap().unwrap();
    assert_eq!(f.state("tree-01"), "free");
}
