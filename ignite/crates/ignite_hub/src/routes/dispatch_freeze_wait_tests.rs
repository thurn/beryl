//! A recovery owner leaves a repaired tip with the daemon and upkeep.

use rusqlite::{Connection, params};
use serde_json::{Value, json};

use ignite_core::fakes::FakeClock;
use ignite_core::fleet::{MachineSetting, MachineState};
use ignite_core::protocol::emergency::EmergencyScope;
use ignite_core::protocol::hub::{CheckState, ResultKey, TipFailure, TipState, TipVerified};
use ignite_core::protocol::tickets::Status;
use ignite_core::tipround::{TIP_STALL_SECONDS, TipCandidate, TipCandidateUpdate};
use ignite_core::traits::Clock;
use ignite_store::hub::{self, checks, fleet_settings, tips};

use super::super::tests::{
    Parent, at, claim, claim_reserved, file_under, free, landed, open, post, register, release,
};
use crate::upkeep::REGRESSION_INACTIVE_SECONDS as INACTIVE_SECONDS;
use crate::upkeep::freeze::{self, FREEZE_SECONDS};

const REPAIRED: &str = "aaaaaaa";
const OWNER: &str = "local_owner";
const REPAIR_OWNER: &str = "repair_owner";
const REGRESSION_CHECK: &str = "unit:regressed";

struct Recovery {
    conn: Connection,
    clock: FakeClock,
    ticket: String,
    repair: String,
}

impl Recovery {
    fn new() -> Self {
        let mut conn = open();
        register(&mut conn);
        let (_, ids) = file_under(
            &mut conn,
            Parent::Loose,
            &[
                ("Original landing", &[], &[]),
                ("Another permitted fix", &["incident"], &[]),
            ],
        );
        let clock = FakeClock::new(at(FREEZE_SECONDS));
        conn.execute(
            "UPDATE tickets SET status = 'closed', landed_at = ?1 WHERE id = ?2",
            params![at(0.0).to_string(), ids[0].as_str()],
        )
        .unwrap();
        conn.execute(
            "UPDATE tickets SET defer_until = ?1 WHERE id = ?2",
            params![
                clock.now().plus_seconds(FREEZE_SECONDS).to_string(),
                ids[1].as_str()
            ],
        )
        .unwrap();
        let report = freeze::pass(
            &mut conn,
            &ignite_core::config::Rules::default(),
            clock.now(),
        )
        .unwrap();
        assert!(report.frozen);
        let ticket = report.filed[0].ticket.clone();
        let mut recovery = Self {
            conn,
            clock,
            ticket,
            repair: ids[1].to_string(),
        };
        let claim = claim(&recovery.ticket, OWNER);
        assert_eq!(recovery.post("/claims", &claim).0, 200);
        recovery.select(REPAIRED);
        recovery
    }

    fn select(&mut self, commit: &str) {
        let change = TipCandidateUpdate {
            superseding: false,
            expected: tips::candidate(&self.conn).unwrap(),
            replacement: TipCandidate::staging(commit.parse().unwrap()),
        };
        assert!(tips::update_candidate(&mut self.conn, &change, self.clock.now()).unwrap());
    }

    fn post(&mut self, path: &str, body: &Value) -> (u16, Value) {
        post(&mut self.conn, path, body, self.clock.now())
    }

    fn beat(&mut self, activity: Option<(&str, &str, ignite_core::time::Timestamp)>) {
        let activity = activity.map(|(commit, handle, progress_at)| {
            json!({"commit": commit, "handle": handle, "progress_at": progress_at})
        });
        let (status, reply) = self.post(
            "/machines/heartbeat",
            &json!({
                "machine": "m-1", "version": "a", "workers": [], "tip_activity": activity
            }),
        );
        assert_eq!(status, 200, "{reply}");
    }

    fn park(&mut self) -> (u16, Value) {
        let mut release = release(&self.ticket, OWNER);
        release["cause"] = json!("await-tip");
        release["reason"] = json!("Repairs landed and the selected round is verifying.");
        self.post("/release", &release)
    }

    fn offer(&mut self) -> Value {
        let (status, offer) = self.post("/next", &free("m-1", &["local_next"]));
        assert_eq!(status, 200, "{offer}");
        offer
    }

    fn assert_parked(&mut self) {
        assert_eq!(self.offer(), Value::Null);
        let ticket = hub::tickets::load(&self.conn, &self.ticket)
            .unwrap()
            .unwrap();
        assert_eq!(ticket.status, Status::Open);
        assert!(ticket.assignee.is_none());
        let emergency = hub::emergency::in_force(&self.conn, self.clock.now())
            .unwrap()
            .unwrap();
        assert_eq!(emergency.scope, EmergencyScope::Landings);
        assert!(emergency.allows(&self.ticket.parse().unwrap(), "land"));
        assert!(emergency.allows(&self.repair.parse().unwrap(), "land"));
    }

    fn assert_claimable(&mut self) {
        let offer = self.offer();
        assert_eq!(offer["ticket"], self.ticket);
        let claim = claim_reserved(&offer, "local_next");
        let (status, reply) = self.post("/claims", &claim);
        assert_eq!(status, 200, "{reply}");
    }

    fn start_and_park(&mut self) {
        self.beat(Some((REPAIRED, "T-1", self.clock.now())));
        let (status, reply) = self.park();
        assert_eq!(status, 200, "{reply}");
        self.assert_parked();
    }

    fn seed_failed_tip_with_off_regression(&mut self) -> String {
        let (_, ids) = file_under(
            &mut self.conn,
            Parent::Loose,
            &[("Regression: unit:regressed", &["regression"], &[])],
        );
        let reg_ticket = ids[0].to_string();
        self.conn
            .execute(
                "UPDATE tickets SET created_at = ?1 WHERE id = ?2",
                params![self.clock.now().to_string(), reg_ticket],
            )
            .unwrap();
        self.conn
            .execute(
                "INSERT INTO checks (name, family, kind, state, check_group)
                 VALUES (?1, 'unit', 'regression', 'off', 'unit')",
                [REGRESSION_CHECK],
            )
            .unwrap();
        self.conn
            .execute(
                "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state, platform)
                 VALUES (?1, ?2, ?3, '0000000', 'open', '')",
                params![REGRESSION_CHECK, reg_ticket, REPAIRED],
            )
            .unwrap();
        let (status, reply) = self.post("/claims", &claim(&reg_ticket, REPAIR_OWNER));
        assert_eq!(status, 200, "{reply}");

        let key = ResultKey {
            check: REGRESSION_CHECK.parse().unwrap(),
            hash: "ac".repeat(32).parse().unwrap(),
            platform: None,
        };
        let observed = serde_json::from_value(json!({
            "commit": REPAIRED,
            "checks": [key]
        }))
        .unwrap();
        tips::note_check_failures(&mut self.conn, &observed).unwrap();
        tips::verified(
            &self.conn,
            &TipVerified {
                commit: REPAIRED.parse().unwrap(),
                machine: "m-1".parse().unwrap(),
                state: TipState::Failed,
                regression_passes: None,
                regression_absences: None,
                failure: Some(TipFailure {
                    checks: vec![key],
                    unverified_commits: vec![REPAIRED.parse().unwrap()],
                }),
                failed_descendant: None,
            },
            self.clock.now(),
        )
        .unwrap();
        let change = TipCandidateUpdate {
            superseding: false,
            expected: tips::candidate(&self.conn).unwrap(),
            replacement: TipCandidate::exhausted(REPAIRED.parse().unwrap()),
        };
        assert!(tips::update_candidate(&mut self.conn, &change, self.clock.now()).unwrap());
        reg_ticket
    }
}

#[test]
fn freeze_recovery_stays_parked_through_progress_and_promotion() {
    let mut recovery = Recovery::new();
    recovery.start_and_park();
    recovery.clock.advance(600.0);
    recovery.beat(Some((REPAIRED, "T-1", recovery.clock.now())));
    recovery.assert_parked();
    recovery.select("bbbbbbb");
    recovery.beat(Some(("bbbbbbb", "T-2", recovery.clock.now())));
    recovery.assert_parked();
    tips::verified(
        &recovery.conn,
        &TipVerified {
            commit: "bbbbbbb".parse().unwrap(),
            machine: "m-1".parse().unwrap(),
            state: TipState::Verified,
            regression_passes: None,
            regression_absences: None,
            failure: None,
            failed_descendant: None,
        },
        recovery.clock.now(),
    )
    .unwrap();
    recovery.beat(None);
    recovery.assert_parked();
    assert!(
        freeze::pass(
            &mut recovery.conn,
            &ignite_core::config::Rules::default(),
            recovery.clock.now()
        )
        .unwrap()
        .lifted
    );
    assert_eq!(
        hub::tickets::load(&recovery.conn, &recovery.ticket)
            .unwrap()
            .unwrap()
            .status,
        Status::Closed
    );
}

#[test]
fn a_required_failure_at_the_current_tip_redispatches_freeze_recovery() {
    let mut recovery = Recovery::new();
    recovery.start_and_park();
    let failure = serde_json::from_value(json!({
        "commit": REPAIRED, "checks": [{"check": "unit:test", "hash": "ac".repeat(32), "platform": null}]
    }))
    .unwrap();
    tips::note_check_failures(&mut recovery.conn, &failure).unwrap();
    recovery.assert_claimable();
}

#[test]
fn a_heartbeat_without_progress_does_not_keep_freeze_recovery_parked() {
    let mut recovery = Recovery::new();
    let progress = recovery.clock.now();
    recovery.start_and_park();
    recovery.clock.advance(TIP_STALL_SECONDS as f64);
    recovery.beat(Some((REPAIRED, "T-1", progress)));
    recovery.assert_claimable();
}

#[test]
fn a_finished_round_without_a_successor_redispatches_freeze_recovery() {
    let mut recovery = Recovery::new();
    recovery.start_and_park();
    recovery.beat(None);
    recovery.assert_claimable();
}

#[test]
fn losing_a_platform_redispatches_freeze_recovery_even_while_another_round_advances() {
    let mut recovery = Recovery::new();
    let (status, reply) = recovery.post(
        "/machines/register",
        &json!({
            "machine": "m-2", "name": "win", "os": "windows", "cores": 8, "memory_mb": 32768,
            "families": [], "version": "a"
        }),
    );
    assert_eq!(status, 200, "{reply}");
    recovery.start_and_park();
    let mut settings = fleet_settings::settings(&recovery.conn).unwrap();
    settings.machines.insert(
        "win".to_owned(),
        MachineSetting {
            state: MachineState::Off,
            ..MachineSetting::default()
        },
    );
    fleet_settings::put(
        &mut recovery.conn,
        settings.version,
        settings,
        "operator",
        recovery.clock.now(),
    )
    .unwrap();
    recovery.assert_claimable();
}

#[test]
fn the_owner_keeps_recovery_if_only_a_superseded_round_is_running() {
    let mut recovery = Recovery::new();
    recovery.beat(Some(("bbbbbbb", "T-1", recovery.clock.now())));
    assert_eq!(recovery.park().0, 409);
    let ticket = hub::tickets::load(&recovery.conn, &recovery.ticket)
        .unwrap()
        .unwrap();
    assert_eq!(ticket.assignee.as_deref(), Some(OWNER));
}

impl Recovery {
    /// Posts `ops` to `/batch` as `ignite ticket close` and `ignite ticket update` do.
    fn batch(&mut self, session: &str, ops: &Value) -> u16 {
        let request = super::super::Request {
            method: "POST".into(),
            path: "/batch".into(),
            query: Vec::new(),
            writer: Some(crate::auth::Writer {
                machine: ignite_core::ids::MachineId::new("m-1").unwrap(),
                actor: session.into(),
            }),
            body: serde_json::to_vec(&json!({ "ops": ops })).unwrap(),
            headers: Vec::new(),
        };
        let now = self.clock.now();
        crate::routes::tickets::handle(&mut self.conn, &request, now)
            .unwrap()
            .status
    }

    fn status(&self, ticket: &str) -> Status {
        hub::tickets::load(&self.conn, ticket)
            .unwrap()
            .unwrap()
            .status
    }

    /// Every way a holder can try to close the recovery ticket is refused.
    fn assert_close_refused(&mut self) {
        let ticket = self.ticket.clone();
        let close = json!({"ticket": ticket, "machine": "m-1", "session": OWNER, "reason": "done"});
        let (status, reply) = self.post("/close", &close);
        assert_eq!(status, 409, "{reply}");
        assert!(
            reply["error"].as_str().unwrap().contains("landings freeze"),
            "{reply}"
        );
        let close = json!([{"op": "close", "id": ticket, "reason": "done"}]);
        assert_eq!(self.batch(OWNER, &close), 409);
        let update = json!([{"op": "update", "id": ticket, "set": {"status": "closed"}}]);
        assert_eq!(self.batch(OWNER, &update), 409);
        assert_ne!(self.status(&ticket), Status::Closed);
    }
}

/// The recovery ticket of a landings freeze stays open until upkeep records that `master`
/// caught up. `ignite close`, `ignite ticket close` and `ignite ticket update --status closed`
/// used to refuse it only while the emergency was still declared on it, so after an incident
/// commander adopted the freeze, the ticket could be closed with `master` still behind.
/// Releasing, landing, adopting and ending the emergency each leave it open.
#[test]
fn the_freeze_ticket_stays_open_until_master_catches_up_whoever_holds_the_freeze() {
    let mut recovery = Recovery::new();
    let ticket = recovery.ticket.clone();
    recovery.assert_close_refused();

    // Releasing gives up the claim and leaves the ticket open.
    let (status, reply) = recovery.post("/release", &release(&ticket, OWNER));
    assert_eq!(status, 200, "{reply}");
    assert_eq!(recovery.status(&ticket), Status::Open);
    assert!(freeze::holds_open(&recovery.conn, &ticket).unwrap());

    // An incident commander adopts the freeze onto their own ticket.
    let (_, ids) = file_under(
        &mut recovery.conn,
        Parent::Loose,
        &[("Incident", &["incident"], &[])],
    );
    let incident = ids[0].to_string();
    assert_eq!(
        recovery.post("/claims", &claim(&incident, "local_i")).0,
        200
    );
    let adopt = json!({"change": "adopt", "ticket": incident, "session": "local_i",
                       "machine": "m-1"});
    let (status, reply) = recovery.post("/emergency", &adopt);
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["emergency"]["ticket"], incident.as_str(), "{reply}");
    assert_eq!(recovery.post("/claims", &claim(&ticket, OWNER)).0, 200);
    recovery.assert_close_refused();

    // A landing under the recovery ticket releases it instead of closing it.
    let (status, reply) = recovery.post("/landed", &landed(&ticket, OWNER, "fix: the tip"));
    assert_eq!(status, 200, "{reply}");
    assert_eq!(recovery.status(&ticket), Status::Open);

    // Ending the emergency ends the pause, not the stall.
    assert_eq!(recovery.post("/claims", &claim(&ticket, OWNER)).0, 200);
    hub::emergency::clear(&recovery.conn).unwrap();
    recovery.assert_close_refused();

    // Once upkeep records that `master` caught up, the holder closes the recovery ticket.
    recovery.clock.advance(60.0);
    recovery
        .conn
        .execute(
            "INSERT INTO tips (commit_sha, seen, verified, state) VALUES ('ccccccc', ?1, ?1, 'verified')",
            [recovery.clock.now().to_string()],
        )
        .unwrap();
    freeze::pass(
        &mut recovery.conn,
        &ignite_core::config::Rules::default(),
        recovery.clock.now(),
    )
    .unwrap();
    assert_ne!(recovery.status(&ticket), Status::Closed);
    let close = json!({"ticket": ticket, "machine": "m-1", "session": OWNER, "reason": "done"});
    let (status, reply) = recovery.post("/close", &close);
    assert_eq!(status, 200, "{reply}");
    assert_eq!(recovery.status(&ticket), Status::Closed);
    assert_ne!(recovery.status(&incident), Status::Closed);
}

#[test]
fn retrying_failed_tip_with_owned_off_regression_keeps_recovery_parked() {
    let mut recovery = Recovery::new();
    let reg_ticket = recovery.seed_failed_tip_with_off_regression();
    recovery.start_and_park();

    // Progress on both the retrying round and the repair keeps recovery parked.
    recovery.clock.advance(INACTIVE_SECONDS / 2.0);
    recovery.beat(Some((REPAIRED, "T-1", recovery.clock.now())));
    recovery
        .conn
        .execute(
            "INSERT INTO comments (ticket, n, author, at, text) VALUES (?1, 1, ?2, ?3, 'investigating')",
            params![reg_ticket, REPAIR_OWNER, recovery.clock.now().to_string()],
        )
        .unwrap();
    recovery.assert_parked();

    // Once the retried tip verifies, upkeep lifts the freeze as usual.
    tips::verified(
        &recovery.conn,
        &TipVerified {
            commit: REPAIRED.parse().unwrap(),
            machine: "m-1".parse().unwrap(),
            state: TipState::Verified,
            regression_passes: None,
            regression_absences: None,
            failure: None,
            failed_descendant: None,
        },
        recovery.clock.now(),
    )
    .unwrap();
    recovery.beat(None);
    recovery.assert_parked();
}

#[test]
fn a_running_repair_can_park_recovery_after_a_required_failure_finishes_the_round() {
    let mut recovery = Recovery::new();
    let reg_ticket = recovery.seed_failed_tip_with_off_regression();
    checks::set_state(&recovery.conn, REGRESSION_CHECK, CheckState::On).unwrap();
    recovery.beat(None);

    let (status, reply) = recovery.park();
    assert_eq!(status, 200, "{reply}");
    recovery.assert_parked();

    let (status, reply) = recovery.post("/release", &release(&reg_ticket, REPAIR_OWNER));
    assert_eq!(status, 200, "{reply}");
    recovery.assert_claimable();
}

#[test]
fn changed_failure_evidence_wakes_recovery_even_with_a_progressing_owner() {
    let mut recovery = Recovery::new();
    recovery.seed_failed_tip_with_off_regression();
    checks::set_state(&recovery.conn, REGRESSION_CHECK, CheckState::On).unwrap();
    recovery.beat(None);
    let (status, reply) = recovery.park();
    assert_eq!(status, 200, "{reply}");
    recovery.assert_parked();

    let changed = serde_json::from_value(json!({
        "commit": REPAIRED,
        "checks": [{ "check": REGRESSION_CHECK, "hash": "bd".repeat(32), "platform": null }]
    }))
    .unwrap();
    tips::note_check_failures(&mut recovery.conn, &changed).unwrap();
    recovery.assert_claimable();
}

#[test]
fn waiting_for_a_required_repair_expires_even_with_recent_progress() {
    let mut recovery = Recovery::new();
    let reg_ticket = recovery.seed_failed_tip_with_off_regression();
    checks::set_state(&recovery.conn, REGRESSION_CHECK, CheckState::On).unwrap();
    recovery.beat(None);
    let (status, reply) = recovery.park();
    assert_eq!(status, 200, "{reply}");
    recovery.assert_parked();

    recovery.clock.advance(TIP_STALL_SECONDS as f64 - 1.0);
    recovery.beat(None);
    recovery
        .conn
        .execute(
            "INSERT INTO comments (ticket, n, author, at, text) VALUES (?1, 1, ?2, ?3, 'gate is running')",
            params![reg_ticket, REPAIR_OWNER, recovery.clock.now().to_string()],
        )
        .unwrap();
    recovery.assert_parked();

    recovery.clock.advance(1.0);
    recovery.assert_claimable();
}

#[test]
fn losing_repair_ownership_wakes_freeze_recovery_immediately() {
    let mut recovery = Recovery::new();
    let reg_ticket = recovery.seed_failed_tip_with_off_regression();
    recovery.start_and_park();

    recovery.clock.advance(1.0);
    recovery.beat(Some((REPAIRED, "T-1", recovery.clock.now())));
    let (status, reply) = recovery.post("/release", &release(&reg_ticket, REPAIR_OWNER));
    assert_eq!(status, 200, "{reply}");
    recovery.assert_claimable();
}

#[test]
fn a_stalled_repair_wakes_freeze_recovery_even_while_tip_retries() {
    let mut recovery = Recovery::new();
    let _reg_ticket = recovery.seed_failed_tip_with_off_regression();
    recovery.start_and_park();

    // Advance past INACTIVE_SECONDS without repair activity while keeping the tip round alive.
    for _ in 0..3 {
        recovery.clock.advance(INACTIVE_SECONDS / 3.0);
        recovery.beat(Some((REPAIRED, "T-1", recovery.clock.now())));
    }
    recovery.assert_claimable();
}

#[test]
fn a_newly_actionable_failure_wakes_freeze_recovery() {
    // Switching the off check back on makes the candidate's recorded failure actionable again.
    let mut recovery = Recovery::new();
    let _reg_ticket = recovery.seed_failed_tip_with_off_regression();
    recovery.start_and_park();
    checks::set_state(&recovery.conn, REGRESSION_CHECK, CheckState::On).unwrap();
    recovery.assert_claimable();

    // A new failing check on the retrying candidate also wakes recovery immediately.
    let mut recovery = Recovery::new();
    let _reg_ticket = recovery.seed_failed_tip_with_off_regression();
    recovery.start_and_park();
    let new_failure = serde_json::from_value(json!({
        "commit": REPAIRED,
        "checks": [{"check": "unit:new_break", "hash": "bd".repeat(32), "platform": null}]
    }))
    .unwrap();
    tips::note_check_failures(&mut recovery.conn, &new_failure).unwrap();
    recovery.assert_claimable();
}

#[test]
fn an_unowned_off_failure_or_lost_platform_wakes_freeze_recovery() {
    // An off check with no open regression ticket cannot park recovery.
    let mut recovery = Recovery::new();
    recovery
        .conn
        .execute(
            "INSERT INTO checks (name, family, kind, state, check_group)
             VALUES (?1, 'unit', 'regression', 'off', 'unit')",
            [REGRESSION_CHECK],
        )
        .unwrap();
    let observed = serde_json::from_value(json!({
        "commit": REPAIRED,
        "checks": [{"check": REGRESSION_CHECK, "hash": "ac".repeat(32), "platform": null}]
    }))
    .unwrap();
    tips::note_check_failures(&mut recovery.conn, &observed).unwrap();
    recovery.beat(Some((REPAIRED, "T-1", recovery.clock.now())));
    assert_eq!(recovery.park().0, 409);

    // Losing a required platform wakes recovery even when the off-check repair is progressing.
    let mut recovery = Recovery::new();
    let (status, reply) = recovery.post(
        "/machines/register",
        &json!({
            "machine": "m-2", "name": "win", "os": "windows", "cores": 8, "memory_mb": 32768,
            "families": [], "version": "a"
        }),
    );
    assert_eq!(status, 200, "{reply}");
    let _reg_ticket = recovery.seed_failed_tip_with_off_regression();
    recovery.start_and_park();

    let mut settings = fleet_settings::settings(&recovery.conn).unwrap();
    settings.machines.insert(
        "win".to_owned(),
        MachineSetting {
            state: MachineState::Off,
            ..MachineSetting::default()
        },
    );
    fleet_settings::put(
        &mut recovery.conn,
        settings.version,
        settings,
        "operator",
        recovery.clock.now(),
    )
    .unwrap();
    recovery.assert_claimable();
}

#[test]
fn ancestor_fallback_candidate_wakes_freeze_recovery() {
    let mut recovery = Recovery::new();
    let _reg_ticket = recovery.seed_failed_tip_with_off_regression();
    recovery.start_and_park();

    let change = TipCandidateUpdate {
        superseding: false,
        expected: tips::candidate(&recovery.conn).unwrap(),
        replacement: TipCandidate::ancestor("9999999".parse().unwrap(), REPAIRED.parse().unwrap()),
    };
    assert!(tips::update_candidate(&mut recovery.conn, &change, recovery.clock.now()).unwrap());
    recovery.beat(Some(("9999999", "T-2", recovery.clock.now())));
    recovery.assert_claimable();
}

#[test]
fn a_failure_whose_fix_landed_after_the_failing_tip_parks_recovery() {
    // The selected tip failed a check, then the check's fix landed and closed its regression
    // ticket. The fix is in a newer tip, so recovery waits for it rather than asking for an
    // open regression ticket that no longer exists.
    let land = |recovery: &mut Recovery, ticket: &str, at: String| {
        recovery
            .conn
            .execute(
                "UPDATE tickets SET status = 'closed', assignee = NULL, landed_at = ?2,
                 closed_at = ?2 WHERE id = ?1",
                params![ticket, at],
            )
            .unwrap();
    };
    let mut recovery = Recovery::new();
    let reg_ticket = recovery.seed_failed_tip_with_off_regression();
    checks::set_state(&recovery.conn, REGRESSION_CHECK, CheckState::On).unwrap();
    recovery.clock.advance(600.0);
    let now = recovery.clock.now().to_string();
    land(&mut recovery, &reg_ticket, now);
    recovery.beat(None);
    let (status, reply) = recovery.park();
    assert_eq!(status, 200, "{reply}");
    recovery.assert_parked();

    // A fix that landed before the tip was seen did not repair the tip's failure.
    let mut recovery = Recovery::new();
    let reg_ticket = recovery.seed_failed_tip_with_off_regression();
    land(&mut recovery, &reg_ticket, at(0.0).to_string());
    recovery.beat(None);
    assert_eq!(recovery.park().0, 409);
}
