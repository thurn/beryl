//! A recovery owner leaves a repaired tip with the daemon and upkeep.

use rusqlite::{Connection, params};
use serde_json::{Value, json};

use ignite_core::fakes::FakeClock;
use ignite_core::fleet::{MachineSetting, MachineState};
use ignite_core::protocol::emergency::EmergencyScope;
use ignite_core::protocol::hub::{TipState, TipVerified};
use ignite_core::protocol::tickets::Status;
use ignite_core::tipround::{TIP_STALL_SECONDS, TipCandidate, TipCandidateUpdate};
use ignite_core::traits::Clock;
use ignite_store::hub::{self, fleet_settings, tips};

use super::super::tests::{
    Parent, at, claim, claim_reserved, file_under, free, open, post, register, release,
};
use crate::upkeep::freeze::{self, FREEZE_SECONDS};

const REPAIRED: &str = "aaaaaaa";
const OWNER: &str = "local_owner";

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

/// While a freeze is in force, its ticket cannot be closed by `ignite close` or
/// `ignite ticket close`, so a ticket for the freeze stopping landings is always open. Once the
/// holder ends the freeze with `ignite emergency end`, the ticket may close.
#[test]
fn the_freeze_ticket_cannot_be_closed_while_the_freeze_is_in_force() {
    let mut recovery = Recovery::new();
    let ticket = recovery.ticket.clone();
    let close = json!({"ticket": ticket, "machine": "m-1", "session": OWNER, "reason": "done"});
    let (status, reply) = recovery.post("/close", &close);
    assert_eq!(status, 409, "{reply}");
    assert!(
        reply["error"].as_str().unwrap().contains("landings freeze"),
        "{reply}"
    );

    let batch = json!({"ops": [{"op": "close", "id": ticket, "reason": "done"}]});
    let request = super::super::Request {
        method: "POST".into(),
        path: "/batch".into(),
        query: Vec::new(),
        writer: Some(crate::auth::Writer {
            machine: ignite_core::ids::MachineId::new("m-1").unwrap(),
            actor: OWNER.into(),
        }),
        body: serde_json::to_vec(&batch).unwrap(),
        headers: Vec::new(),
    };
    let now = recovery.clock.now();
    let response = crate::routes::tickets::handle(&mut recovery.conn, &request, now).unwrap();
    assert_eq!(response.status, 409);
    let stored = hub::tickets::load(&recovery.conn, &ticket)
        .unwrap()
        .unwrap();
    assert_ne!(stored.status, Status::Closed);

    // `ignite emergency end` from the holder ends the freeze, and the ticket may close.
    hub::emergency::clear(&recovery.conn).unwrap();
    let (status, reply) = recovery.post("/close", &close);
    assert_eq!(status, 200, "{reply}");
}
