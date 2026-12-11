//! The agents–gate link on the gate part's one-machine rig (`gate/tests.rs`), whose commands
//! finish the moment they start unless a test holds their effects back. Ticket `T` is claimed by
//! session `S` and changes `src/a.rs` in area `core`; family `a`, which builds, runs at every
//! gate, so a verdict landing over a later commit rechecks `a:x`.

use super::*;
use crate::events::{FiledKind, MachineId};
use crate::gate::tests::{Rig, T, rig};
use crate::state::{SimCommit, SimSession, SimTicket};

const S: SessionId = SessionId(3);

fn claimed(started: SimTime) -> (Rig, Gates) {
    let mut rig = rig(Vec::new());
    rig.state.tickets.insert(
        T,
        SimTicket {
            id: T,
            name: "T".to_owned(),
            epic: None,
            product: true,
            priority: 2,
            status: TicketStatus::Claimed(S),
        },
    );
    rig.state.sessions.insert(
        S,
        SimSession {
            id: S,
            ticket: T,
            machine: MachineId(0),
            started,
        },
    );
    let mut gates = Gates::default();
    gates.changes.insert(
        "T".to_owned(),
        (vec!["core".to_owned()], vec!["src/a.rs".to_owned()]),
    );
    (rig, gates)
}

/// Asks for `T`'s `land` gate and runs it to its end.
fn land_gate(rig: &mut Rig, gates: &mut Gates) {
    rig.state.gate_requests.push(state::GateRequest {
        session: S,
        ticket: T,
        machine: MachineId(0),
        attempt: 1,
        land: true,
        recorded: Vec::new(),
        recorded_failures: Vec::new(),
        fixed: Vec::new(),
    });
    let mut fx = Effects::default();
    gates.take(
        rig.now,
        &mut rig.gate,
        &mut rig.builds,
        &mut rig.defects,
        &mut rig.state,
        &mut fx,
    );
    rig.settle(fx);
}

/// Polls the link; returns the effects, whose commands have not been run.
fn poll(rig: &mut Rig, gates: &mut Gates) -> Effects {
    let mut fx = Effects::default();
    gates.poll(
        rig.now,
        &mut rig.gate,
        &mut rig.builds,
        &mut rig.defects,
        &mut rig.state,
        &mut fx,
    );
    fx
}

/// Lands two commits after `T`'s claim at 500 ms, at 600 ms and 700 ms.
fn two_landings(rig: &mut Rig) {
    rig.staging(&[&["docs/one.md"], &["docs/two.md"]]);
    rig.state.staging[0].at = SimTime(600);
    rig.state.staging[1].at = SimTime(700);
}

#[test]
fn a_gate_whose_tree_was_leased_before_two_landings_rechecks_over_them() {
    let (mut rig, mut gates) = claimed(SimTime(500));
    two_landings(&mut rig);
    // The gate starts at 1,000 ms on the tip of the claim, before both landings: its base is
    // no commit at all, not the tip it starts on.
    land_gate(&mut rig, &mut gates);
    assert_eq!(rig.gate.outcome(T).unwrap().base, None);
    rig.started.clear();
    let fx = poll(&mut rig, &mut gates);
    rig.settle(fx);
    // The landing is replayed over both commits, so the building family's check runs again.
    let out = rig.gate.outcome(T).unwrap();
    assert!(out.recheck && out.passed);
    assert_eq!(rig.ran(), vec!["a:x"]);
    assert!(rig.started.iter().all(|s| s.family.as_deref() == Some("a")));
    assert_eq!(rig.state.staging.len(), 3);
    assert!(matches!(
        rig.state.staging[2].landing,
        Landing::Ticket {
            ticket: T,
            replayed: true
        }
    ));
    poll(&mut rig, &mut gates);
    let report = &rig.state.gate_reports[&S];
    assert!(report.failures.is_empty() && !report.frozen);
}

#[test]
fn a_freeze_that_starts_during_a_recheck_holds_the_landing_until_it_ends() {
    let (mut rig, mut gates) = claimed(SimTime(0));
    land_gate(&mut rig, &mut gates);
    two_landings(&mut rig);
    // The landing starts its rechecks; the freeze begins before they end.
    let rechecks = poll(&mut rig, &mut gates);
    assert!(!rechecks.start.is_empty());
    rig.state.frozen = true;
    rig.settle(rechecks);
    // The rechecks passed, but nothing was pushed and the gate's verdict still stands.
    assert_eq!(rig.state.staging.len(), 2);
    assert!(!rig.gate.outcome(T).unwrap().recheck);
    let fx = poll(&mut rig, &mut gates);
    assert!(fx.start.is_empty());
    assert!(!rig.state.gate_reports.contains_key(&S));
    assert_eq!(gates.pending[&S].phase, Phase::Frozen);

    // A third landing comes while the freeze holds; once it ends, the landing rechecks from the
    // verdict's base over all three and lands.
    rig.state.staging.push(SimCommit {
        id: CommitId(2),
        ..rig.state.staging[1].clone()
    });
    assert!(poll(&mut rig, &mut gates).start.is_empty());
    rig.state.frozen = false;
    let fx = poll(&mut rig, &mut gates);
    assert!(!fx.start.is_empty());
    rig.settle(fx);
    assert_eq!(rig.gate.landed(T), Some(CommitId(3)));
    poll(&mut rig, &mut gates);
    assert!(rig.state.gate_reports[&S].failures.is_empty());
    assert!(gates.pending.is_empty());
}

#[test]
fn under_release_a_freeze_after_the_gate_answers_the_worker_frozen() {
    let (mut rig, mut gates) = claimed(SimTime(0));
    rig.state.scenario.upkeep.on_freeze = OnFreeze::Release;
    land_gate(&mut rig, &mut gates);
    two_landings(&mut rig);
    let rechecks = poll(&mut rig, &mut gates);
    rig.state.frozen = true;
    rig.settle(rechecks);
    poll(&mut rig, &mut gates);
    let report = &rig.state.gate_reports[&S];
    assert!(report.frozen && report.failures.is_empty());
    assert!(gates.pending.is_empty());
    assert_eq!(rig.state.staging.len(), 2);
}

#[test]
fn a_justiciar_ticket_lands_through_the_freeze() {
    let (mut rig, mut gates) = claimed(SimTime(0));
    rig.state.emergency_labelled.insert(T);
    rig.state.frozen = true;
    land_gate(&mut rig, &mut gates);
    let fx = poll(&mut rig, &mut gates);
    rig.settle(fx);
    assert_eq!(rig.gate.landed(T), Some(CommitId(0)));
    // A ticket the run filed as a justiciar ticket passes too, as before.
    assert!(rig.state.landing_allowed(T));
    rig.state.emergency_labelled.clear();
    assert!(!rig.state.landing_allowed(T));
    rig.state.filed.insert(T, FiledKind::Justiciar);
    assert!(rig.state.landing_allowed(T));
}
