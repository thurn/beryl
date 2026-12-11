//! Finds the ticket a command is doing work for before it enters the core queue, and from it
//! the command's place in the queue: agent priority for a ticket that holds master back, and
//! [`Urgency`] for an emergency's ticket, a ticket the emergency in force lets land, or a rushed
//! session (see [`crate::rush`]).
//!
//! A tip round's work before `master` moves is also placed as an emergency while `master` lags.
//! On 2026-12-09 `master` stood still for over four hours. The tip round checking the candidate
//! had every core of the tip reserve in use, so the rest of its commands waited for shared cores
//! in `tip`, below `agent`, and agents held all of them. The tip round is the only thing that
//! can end a master-lag emergency, so while the hub has a master-lag justiciar ticket open, the
//! round's commands on the tip reserve go ahead of agent and land work, and shrinking grants of
//! lower ranks give cores back for them, as for a justiciar ticket's commands.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ignite_core::dispatch::JUSTICIAR;
use ignite_core::ids::TicketId;
use ignite_core::protocol::Class;
use ignite_core::protocol::tickets::{Status, Ticket, TicketQuery, WholeTicket};
use ignite_core::time::Timestamp;
use ignite_core::traits::{Clock, CommandSpec, Hub};
use ignite_hub::upkeep::filing::SIGNATURE_KEY;
use ignite_hub::upkeep::justiciar::MASTER_LAG_SUBJECT;
use ignite_hub::upkeep::signature::Signature;
use ignite_store::{local::trees, mirror};
use rusqlite::{Connection, OpenFlags};

use super::SupervisedLauncher;
use crate::handles::lock;
use crate::sched::Urgency;

pub(super) struct AgentPriority {
    trees: Mutex<Connection>,
    mirror_path: PathBuf,
    mirror: Mutex<Option<Connection>>,
    hub: Arc<dyn Hub>,
    clock: Arc<dyn Clock>,
    master_lag_signature: String,
    /// When the hub was last asked whether a master-lag justiciar ticket is open, and its
    /// answer ([`AgentPriority::master_lags`]).
    master_lag: Mutex<Option<(Timestamp, bool)>>,
}

/// How long the hub's answer to whether `master` lags is used before it is asked again. A
/// master-lag ticket is filed after hours of lag, so a minute's delay in noticing it opened or
/// closed costs little, and a tip round's commands do not each wait on the hub.
const MASTER_LAG_RECHECK_SECONDS: f64 = 60.0;

/// The ticket that held master back, if any, and the urgency, for one command.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Placing {
    pub(super) priority_ticket: Option<TicketId>,
    pub(super) urgency: Option<Urgency>,
}

/// The labels of the tickets whose commands go ahead of every class but tip builds. Public
/// because the simulator (`ignite_sim`) places its commands by the same labels.
pub const EMERGENCY_LABELS: [&str; 2] = ["incident", JUSTICIAR];

impl SupervisedLauncher {
    /// Looks up the ticket a command names or the ticket that leases its tree. Read the local
    /// mirror first so a command can usually enter the queue without a hub round trip.
    #[must_use]
    pub fn with_agent_priority(
        mut self,
        trees: Connection,
        mirror_path: PathBuf,
        hub: Arc<dyn Hub>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        self.agent_priority = Some(AgentPriority {
            trees: Mutex::new(trees),
            mirror_path,
            mirror: Mutex::new(None),
            hub,
            clock,
            master_lag_signature: Signature::of_subject(MASTER_LAG_SUBJECT, JUSTICIAR).key(),
            master_lag: Mutex::new(None),
        });
        self
    }
}

impl AgentPriority {
    /// Where `spec`'s command goes in the core queue. `agent` and `land` commands, the work of
    /// a ticket's own session and its landing, are placed by their ticket. A tip round's
    /// command on the tip reserve, which it runs before `master` moves, is an emergency while
    /// `master` lags (see the module comment). Other tip work, experiments and idle work keep
    /// their class. An emergency ranks above a rush, so a rushed command still reads its
    /// ticket's labels.
    pub(super) fn place(&self, spec: &CommandSpec) -> Placing {
        if spec.class == Class::Tip {
            return Placing {
                priority_ticket: None,
                urgency: (spec.reserve.is_some() && self.master_lags())
                    .then_some(Urgency::Emergency),
            };
        }
        if !matches!(spec.class, Class::Agent | Class::Land) {
            return Placing::default();
        }
        let row = spec
            .tree
            .as_ref()
            .and_then(|tree| trees::get(&lock(&self.trees), tree.as_str()).ok().flatten());
        let Some(id) = spec
            .ticket
            .clone()
            .or_else(|| TicketId::new(row.as_ref()?.ticket.clone()?).ok())
        else {
            return Placing::default();
        };
        let session = row.as_ref().and_then(|row| row.session.as_deref());
        let rushed = crate::rush::rushed(&lock(&self.trees), self.clock.now(), Some(&id), session);
        let ticket = self
            .mirrored(&id)
            .or_else(|| self.hub.ticket(&id).ok().map(|detail| detail.ticket))
            .filter(|ticket| ticket.status != Status::Closed);
        let emergency = ticket.as_ref().is_some_and(|ticket| {
            ticket
                .labels
                .iter()
                .any(|label| EMERGENCY_LABELS.contains(&label.as_str()))
        }) || self.may_land_in_emergency(&id);
        let holds = spec.class == Class::Agent
            && ticket
                .as_ref()
                .is_some_and(|ticket| holds_master(ticket, &self.master_lag_signature));
        Placing {
            priority_ticket: holds.then_some(id),
            urgency: if emergency {
                Some(Urgency::Emergency)
            } else if rushed {
                Some(Urgency::Rush)
            } else {
                None
            },
        }
    }

    /// Whether the hub has a master-lag justiciar ticket open, asked at most once in
    /// [`MASTER_LAG_RECHECK_SECONDS`]. When the hub cannot be reached, the last answer stands.
    fn master_lags(&self) -> bool {
        let now = self.clock.now();
        let mut cached = lock(&self.master_lag);
        if let Some((asked, lags)) = *cached
            && now.seconds_since(asked) < MASTER_LAG_RECHECK_SECONDS
        {
            return lags;
        }
        let query = TicketQuery {
            label_any: vec![JUSTICIAR.to_owned()],
            ..TicketQuery::default()
        };
        let lags = match self.hub.tickets(&query) {
            Ok(tickets) => tickets.iter().any(|ticket| {
                ticket.status != Status::Closed && is_master_lag(ticket, &self.master_lag_signature)
            }),
            Err(_) => cached.is_some_and(|(_, lags)| lags),
        };
        *cached = Some((now, lags));
        lags
    }

    /// Whether the emergency in force lets `id` land: its own ticket, or one it allows, such as
    /// the regression ticket or a recovery ticket. During the landings freeze of 2026-12-09 only
    /// the regression ticket had priority for cores, and the justiciar's fix for the failing
    /// tip check waited behind ordinary ticket work.
    fn may_land_in_emergency(&self, id: &TicketId) -> bool {
        crate::emergency::in_force_in(&lock(&self.trees), self.clock.now())
            .is_some_and(|emergency| emergency.allows(id, "land"))
    }

    fn mirrored(&self, id: &TicketId) -> Option<Ticket> {
        let mut mirror = lock(&self.mirror);
        if mirror.is_none() {
            *mirror =
                Connection::open_with_flags(&self.mirror_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .ok();
        }
        let row = mirror::latest(mirror.as_ref()?, id.as_str()).ok()??;
        let whole: WholeTicket = serde_json::from_str(&row.whole_json).ok()?;
        Some(whole.ticket)
    }
}

fn holds_master(ticket: &Ticket, master_lag_signature: &str) -> bool {
    ticket.labels.iter().any(|label| label == "regression")
        || is_master_lag(ticket, master_lag_signature)
}

/// Whether `ticket` is the justiciar's master-lag ticket.
fn is_master_lag(ticket: &Ticket, master_lag_signature: &str) -> bool {
    ticket.labels.iter().any(|label| label == JUSTICIAR)
        && ticket
            .metadata
            .get(SIGNATURE_KEY)
            .and_then(serde_json::Value::as_str)
            == Some(master_lag_signature)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ignite_core::fakes::{FakeClock, FakeHub};
    use ignite_core::ids::TreeId;
    use ignite_core::time::Timestamp;
    use ignite_core::traits::Reserve;
    use serde_json::json;

    /// A launcher whose local database leases `tree-01` to `FIX`, and the spec of an agent
    /// command in that tree.
    fn launcher(hub: &Arc<FakeHub>) -> (SupervisedLauncher, CommandSpec) {
        launcher_at(hub, Arc::new(FakeClock::new(Timestamp::EPOCH)))
    }

    fn launcher_at(hub: &Arc<FakeHub>, clock: Arc<FakeClock>) -> (SupervisedLauncher, CommandSpec) {
        let db = ignite_store::local::open_in_memory().unwrap();
        trees::upsert(
            &db,
            &ignite_store::local::rows::Tree {
                id: "tree-01".to_owned(),
                path: "/trees/tree-01".to_owned(),
                kind: "ticket".to_owned(),
                state: "leased".to_owned(),
                ticket: Some("FIX".to_owned()),
                session: None,
                branch: None,
                built_commit: None,
                leased_at: None,
                last_used: None,
                owner: None,
                landing_refused_by_freeze: false,
            },
        )
        .unwrap();
        let launcher = SupervisedLauncher::with_command(Vec::new(), PathBuf::new())
            .with_agent_priority(db, PathBuf::new(), hub.clone(), clock);
        let spec = CommandSpec {
            args: vec!["test".to_owned()],
            cwd: PathBuf::from("/trees/tree-01"),
            env: Vec::new(),
            class: Class::Agent,
            cores: 4,
            resources: Vec::new(),
            grows: false,
            tree: Some(TreeId::new("tree-01").unwrap()),
            ticket: None,
            hang_limit_s: None,
            reserve: None,
        };
        (launcher, spec)
    }

    fn fix() -> TicketId {
        TicketId::new("FIX").unwrap()
    }

    fn ticket(
        labels: &[&str],
        metadata: &serde_json::Value,
    ) -> ignite_core::protocol::tickets::TicketDetail {
        serde_json::from_value(json!({
            "id": fix(), "parent": null, "next_child": 1, "title": "Fix",
            "type": "task", "status": "in_progress", "priority": 0, "assignee": null,
            "labels": labels, "metadata": metadata, "defer_until": null, "close_reason": null,
            "created_at": "2026-11-21T00:00:00.000Z", "created_by": "test",
            "updated_at": "2026-11-21T00:00:00.000Z", "closed_at": null, "version": 1,
            "edges": [], "children": [], "ready": false, "blocked_by": [],
        }))
        .unwrap()
    }

    fn placing(priority_ticket: Option<TicketId>, urgency: Option<Urgency>) -> Placing {
        Placing {
            priority_ticket,
            urgency,
        }
    }

    #[test]
    fn a_leased_tree_supplies_the_ticket_and_only_master_blockers_get_priority() {
        let hub = Arc::new(FakeHub::default());
        let (launcher, spec) = launcher(&hub);
        let priority = launcher.agent_priority.as_ref().unwrap();
        hub.insert_ticket(ticket(&[], &json!({})));
        assert_eq!(priority.place(&spec), placing(None, None));
        hub.insert_ticket(ticket(&["regression"], &json!({})));
        assert_eq!(priority.place(&spec), placing(Some(fix()), None));
        // Every justiciar ticket is an emergency; only a master-lag one holds master back.
        let emergency = Some(Urgency::Emergency);
        hub.insert_ticket(ticket(&[JUSTICIAR], &json!({})));
        assert_eq!(priority.place(&spec), placing(None, emergency));
        let master_lag = json!({SIGNATURE_KEY: priority.master_lag_signature});
        hub.insert_ticket(ticket(&[JUSTICIAR], &master_lag));
        assert_eq!(priority.place(&spec), placing(Some(fix()), emergency));
        hub.insert_ticket(ticket(&["incident"], &json!({})));
        assert_eq!(priority.place(&spec), placing(None, emergency));
        // Tip rounds keep their class whatever their ticket.
        let tip = CommandSpec {
            class: Class::Tip,
            ..spec
        };
        assert_eq!(priority.place(&tip), placing(None, None));
    }

    /// A ticket that the emergency in force lets land gets cores as an emergency, whatever its
    /// labels, and loses that once the emergency lapses.
    #[test]
    fn a_ticket_the_emergency_lets_land_is_placed_as_an_emergency() {
        use ignite_core::ids::{MachineId, SessionId};
        use ignite_core::protocol::emergency::{Allowance, Emergency, EmergencyScope};

        let hub = Arc::new(FakeHub::default());
        let clock = Arc::new(FakeClock::new(Timestamp::EPOCH));
        let (launcher, spec) = launcher_at(&hub, clock.clone());
        let priority = launcher.agent_priority.as_ref().unwrap();
        hub.insert_ticket(ticket(&[], &json!({})));
        assert_eq!(priority.place(&spec), placing(None, None));
        let emergency = Emergency {
            ticket: TicketId::new("TJUS1").unwrap(),
            session: SessionId::new("local_j").unwrap(),
            machine: MachineId::new("m-1").unwrap(),
            declared_at: Timestamp::EPOCH,
            renewed_at: Timestamp::EPOCH,
            scope: EmergencyScope::Landings,
            allowed: vec![Allowance {
                ticket: fix(),
                verb: Some("land".to_owned()),
            }],
            until_master_holds: None,
        };
        crate::emergency::keep_in(&lock(&priority.trees), &emergency);
        let urgent = placing(None, Some(Urgency::Emergency));
        assert_eq!(priority.place(&spec), urgent);
        clock.advance(emergency.expires_at().seconds_since(Timestamp::EPOCH));
        assert_eq!(priority.place(&spec), placing(None, None));
    }

    /// A rush on the tree's ticket places its commands, and its landing's, as a rush.
    #[test]
    fn a_rushed_tickets_commands_and_landing_are_rushed() {
        let hub = Arc::new(FakeHub::default());
        let (launcher, spec) = launcher(&hub);
        let priority = launcher.agent_priority.as_ref().unwrap();
        hub.insert_ticket(ticket(&[], &json!({})));
        let session = ignite_core::ids::SessionId::new("local_r").unwrap();
        crate::rush::start(
            &lock(&priority.trees),
            Timestamp::EPOCH,
            &session,
            Some(fix()),
        )
        .unwrap();
        assert_eq!(priority.place(&spec), placing(None, Some(Urgency::Rush)));
        let landing = CommandSpec {
            class: Class::Land,
            tree: None,
            ticket: Some(fix()),
            ..spec
        };
        assert_eq!(priority.place(&landing), placing(None, Some(Urgency::Rush)));
    }

    /// A tip round's commands before `master` moves, those on the tip reserve, are an
    /// emergency only while a master-lag justiciar ticket is open. The hub is asked again once
    /// its last answer is a minute old.
    #[test]
    fn a_tip_rounds_reserved_commands_are_an_emergency_only_while_master_lags() {
        let hub = Arc::new(FakeHub::default());
        let clock = Arc::new(FakeClock::new(Timestamp::EPOCH));
        let (launcher, spec) = launcher_at(&hub, clock.clone());
        let priority = launcher.agent_priority.as_ref().unwrap();
        let round = CommandSpec {
            class: Class::Tip,
            reserve: Some(Reserve::TipRound),
            ..spec.clone()
        };
        let after_move = CommandSpec {
            class: Class::Tip,
            ..spec
        };
        // A justiciar ticket about something else is not master lag.
        hub.insert_ticket(ticket(&[JUSTICIAR], &json!({})));
        assert_eq!(priority.place(&round), placing(None, None));

        let master_lag = json!({SIGNATURE_KEY: priority.master_lag_signature});
        let mut lag = ticket(&[JUSTICIAR], &master_lag);
        hub.insert_ticket(lag.clone());
        // The hub's answer of a moment ago still stands.
        assert_eq!(priority.place(&round), placing(None, None));
        clock.advance(MASTER_LAG_RECHECK_SECONDS);
        let emergency = Some(Urgency::Emergency);
        assert_eq!(priority.place(&round), placing(None, emergency));
        for build in [Reserve::TipBuild, Reserve::TipRound] {
            let reserved = CommandSpec {
                reserve: Some(build),
                ..round.clone()
            };
            assert_eq!(priority.place(&reserved), placing(None, emergency));
        }
        // Tip work after `master` moves keeps its class.
        assert_eq!(priority.place(&after_move), placing(None, None));

        lag.ticket.status = Status::Closed;
        hub.insert_ticket(lag);
        clock.advance(MASTER_LAG_RECHECK_SECONDS);
        assert_eq!(priority.place(&round), placing(None, None));
    }
}
