//! Which machines can take a ticket that holds `master` back.

use std::collections::{BTreeMap, HashSet};

use rusqlite::{Connection, params};

use ignite_core::config::Os;
use ignite_core::dispatch::{JUSTICIAR, ReadyTicket, TicketKind, label};
use ignite_core::fleet::{FleetSettings, MachineState};
use ignite_core::ids::MachineId;
use ignite_core::mix::{self, ProviderLoad};
use ignite_core::plan_usage::{Hold, model_for_tier};
use ignite_core::protocol::hub::{MachineFree, ProviderOffer, Reservation};
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::{capacity, fleet, provider_usage, tickets};

use super::super::releasing::{landing_freeze, landing_retry_blocked};
use crate::routes::dispatch::mix as dispatch_mix;
use crate::upkeep::filing::BLOCKED_TIPS_KEY;
use crate::upkeep::{justiciar, regressions};

/// The states of a regression whose check still fails, so that its ticket holds `master` back.
pub const FAILING: [&str; 2] = ["open", ignite_store::hub::tips::REOPENED];

// A finished tip, including one superseded by a later round, no longer gives its repairs
// precedence.
const HOLDS_TIP: &str = "EXISTS (
    SELECT 1 FROM json_each(t.metadata, '$.' || ?1) blocked
    JOIN tips ON tips.commit_sha = blocked.value
    WHERE tips.state IN ('seen', 'verifying')
)";

pub(super) fn tip_blockers(conn: &Connection) -> Result<HashSet<String>> {
    let mut select = conn.prepare_cached(&format!(
        "SELECT t.id FROM tickets t WHERE t.status = 'open' AND {HOLDS_TIP}"
    ))?;
    Ok(select
        .query_map([BLOCKED_TIPS_KEY], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// How far a pause limits what a machine is offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paused {
    /// Every ready ticket may be offered.
    No,
    /// Only a ticket that holds `master` back, while the machine holds none already.
    MasterOnly,
    /// Nothing at all.
    Everything,
}

/// A daemon can ask for master blockers only even on an Active machine, for example when
/// its commands are waiting for cores. Only `ChecksOnly` machines defer to `Active` machines.
/// `ignite pool pause --all --except-holding-master` limits every machine to master blockers,
/// so the regression and justiciar tickets that would get `master` moving still start.
pub fn paused(
    conn: &Connection,
    free: &MachineFree,
    state: MachineState,
    now: Timestamp,
) -> Result<Paused> {
    let fleet = fleet::fleet_pause(conn, now)?;
    Ok(
        if state == MachineState::Off || fleet == fleet::FleetPause::Everything {
            Paused::Everything
        } else if state == MachineState::ChecksOnly
            || free.master_only
            || fleet == fleet::FleetPause::ExceptHoldingMaster
        {
            Paused::MasterOnly
        } else {
            Paused::No
        },
    )
}

pub(super) struct Fallback<'a> {
    free: &'a MachineFree,
    settings: &'a FleetSettings,
    holds: BTreeMap<String, Vec<Hold>>,
    active: Vec<ActiveMachine>,
}

struct ActiveMachine {
    name: String,
    os: Os,
    families: Vec<String>,
    providers: Providers,
}

enum Providers {
    Reported {
        offers: Vec<ProviderOffer>,
        loads: Vec<ProviderLoad>,
    },
    Legacy(Vec<String>),
}

impl<'a> Fallback<'a> {
    pub(super) fn load(
        conn: &Connection,
        settings: &'a FleetSettings,
        heard: &HashSet<String>,
        free: &'a MachineFree,
        now: Timestamp,
    ) -> Result<Self> {
        let reports = capacity::latest(conn, now)?;
        let holds = provider_usage::held(conn, settings, now)?;
        let active = fleet::machines(conn)?
            .into_iter()
            .filter(|machine| {
                machine.id != free.machine.as_str()
                    && settings.machine(&machine.name).state == MachineState::Active
                    && heard.contains(&machine.name.to_ascii_lowercase())
            })
            .map(|machine| {
                let report = machine
                    .id
                    .parse::<MachineId>()
                    .ok()
                    .and_then(|id| reports.get(&id));
                let providers = if let Some(report) = report {
                    let offers = dispatch_mix::offers(report);
                    let loads = dispatch_mix::peer_loads(&offers, settings, &holds);
                    Providers::Reported { offers, loads }
                } else {
                    let mut names: Vec<String> =
                        serde_json::from_str(&machine.cli_apps).unwrap_or_default();
                    if names.is_empty() {
                        // Older daemons did not list their CLIs, but identified each worker.
                        names.extend(
                            fleet::workers(conn, &machine.id)?
                                .into_iter()
                                .map(|worker| worker.app),
                        );
                    }
                    Providers::Legacy(names)
                };
                let (os, families) =
                    fleet::parse_dispatch_capabilities(&machine.os, &machine.families)?;
                Ok(ActiveMachine {
                    name: machine.name,
                    os,
                    families,
                    providers,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            free,
            settings,
            holds,
            active,
        })
    }

    /// Defer to an active machine that satisfies the ticket's OS, check families, pins and
    /// model. Worker room and busy cores do not affect precedence for master blockers.
    pub(super) fn allows(&self, ticket: &ReadyTicket) -> bool {
        let name = self
            .free
            .name
            .as_deref()
            .unwrap_or(self.free.machine.as_str());
        holds_master(ticket)
            && ignite_core::dispatch::os_and_families_fit(self.free, ticket)
            && ticket.pins.admits_machine(name)
            && !self.active.iter().any(|machine| {
                ticket.pins.admits_machine(&machine.name)
                    && ticket.platform_fits(machine.os, &machine.families)
                    && self.provider_fits(&machine.providers, ticket)
            })
    }

    fn provider_fits(&self, providers: &Providers, ticket: &ReadyTicket) -> bool {
        let tier = label(&ticket.labels, "tier:");
        match providers {
            Providers::Reported { offers, loads } => {
                mix::choose(loads, offers, tier, ticket.pins.provider.as_deref()).is_ok()
            }
            Providers::Legacy(names) => names.iter().any(|name| {
                ticket.pins.admits_provider(name)
                    && self
                        .settings
                        .provider(name)
                        .takes_ticket(ticket.pins.pinned_to_provider(name))
                    && self.holds.get(name).is_none_or(|holds| {
                        let model_ids = BTreeMap::new();
                        let model = model_for_tier(name, tier, &model_ids, None);
                        holds.iter().all(|hold| !hold.holds_model(model))
                    })
            }),
        }
    }
}

/// Whether the ticket holds `master` back: a justiciar ticket, a failing regression, or a
/// repair reported by tip verification.
pub fn holds_master(ticket: &ReadyTicket) -> bool {
    ticket.holds_tip
        || ticket.kind == TicketKind::Regression
        || ticket.labels.iter().any(|l| l == JUSTICIAR)
}

/// A checks-only machine has one repair slot. Compare the escalation with its own
/// regression so other emergencies keep their usual place in the queue.
pub(super) fn defer_escalation<'a, I: Iterator<Item = &'a ReadyTicket>>(
    conn: &Connection,
    paused: Paused,
    ticket: &ReadyTicket,
    now: Timestamp,
    eligible: impl FnOnce() -> I,
    can_start: impl Fn(&ReadyTicket) -> bool,
) -> Result<Option<String>> {
    let yields = paused == Paused::MasterOnly
        && ticket.labels.iter().any(|label| label == JUSTICIAR)
        && justiciar::yields_to_repair(conn, ticket.id.as_str(), now, |regression| {
            eligible().any(|repair| {
                repair.id.as_str() == regression
                    && repair.kind == TicketKind::Regression
                    && can_start(repair)
            })
        })?;
    Ok(yields.then(|| "the regression can use this machine's repair slot".to_owned()))
}

fn has_blocker(conn: &Connection, filter: &str, key: &str) -> Result<bool> {
    let mut query = conn.prepare_cached(&format!(
        "SELECT EXISTS (SELECT 1 FROM tickets t WHERE ({filter})
         AND ({HOLDS_TIP}
           OR t.id IN (SELECT ticket FROM regressions WHERE state IN (?2, ?3))
           OR EXISTS (SELECT 1 FROM json_each(t.labels) WHERE value = ?4)))"
    ))?;
    Ok(query.query_row(
        params![BLOCKED_TIPS_KEY, FAILING[0], FAILING[1], JUSTICIAR, key],
        |row| row.get(0),
    )?)
}

/// Whether the ticket with ID `id` holds `master` back, as [`holds_master`] says of a ready one.
pub(super) fn holds_master_id(conn: &Connection, id: &str) -> Result<bool> {
    has_blocker(conn, "t.id = ?5", id)
}

/// What [`retry_reservation`] found among the idle workers' live reservations.
#[derive(Default)]
pub(super) struct Retry {
    /// The reservation to give again, with `master_blocker` as it is now.
    pub found: Option<Reservation>,
    /// Reservations that may no longer start, to be released: during a landings freeze, while
    /// the ticket is the parked recovery, or once its regression passes.
    pub blocked: Vec<Reservation>,
}

/// Replays a reservation whose reply was lost. If the requester is limited to master blockers,
/// it can retry an offer that still holds master back. It only reads: the caller releases
/// [`Retry::blocked`] and corrects the found reservation's `master_blocker` while it holds the
/// write lock.
pub(super) fn retry_reservation(
    conn: &Connection,
    free: &MachineFree,
    paused: Paused,
    now: Timestamp,
) -> Result<Retry> {
    let machine = free.machine.as_str();
    let freeze = landing_freeze(conn, now)?;
    let mut retry = Retry::default();
    for worker in &free.idle_workers {
        let Some(mut reservation) =
            fleet::reservation_for_worker(conn, machine, worker.session.as_str())?
        else {
            continue;
        };
        if let Some(ticket) = tickets::load(conn, reservation.ticket.as_str())?
            && (landing_retry_blocked(&ticket, freeze.as_ref())
                || crate::upkeep::freeze::parked_recovery(conn, now)?.as_ref() == Some(&ticket.id)
                || justiciar::parked_master_lag(conn, &ticket, now)?
                || regressions::passing(conn, &ticket)?.is_some())
        {
            retry.blocked.push(reservation);
            continue;
        }
        reservation.master_blocker = has_blocker(conn, "t.id = ?5", reservation.ticket.as_str())?;
        if paused == Paused::No || reservation.master_blocker {
            retry.found = Some(reservation);
            return Ok(retry);
        }
    }
    Ok(retry)
}

/// Whether `machine` already works or has reserved a ticket that holds `master` back, so that
/// a checks-only machine gives such tickets to one worker at a time.
pub fn holds_one(conn: &Connection, machine: &str) -> Result<bool> {
    has_blocker(
        conn,
        "(t.status = 'in_progress' AND t.machine = ?5)
         OR t.id IN (SELECT ticket FROM reservations WHERE machine = ?5)",
        machine,
    )
}

#[cfg(test)]
#[path = "dispatch_held_tests.rs"]
mod tests;
