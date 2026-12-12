//! The allocation policy for the queue snapshot, including which work is parked.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension};

use ignite_core::dispatch::{self, ReadyTicket, SavedWork};
use ignite_core::ids::TicketId;
use ignite_core::protocol::tickets::{REVERTED_KEY, Ticket};
use ignite_core::shares::{self, EpicDemand, Group};
use ignite_core::time::Timestamp;
use ignite_store::Result;

use super::super::releasing::is_landing_retry;
use super::Snapshot;
use crate::upkeep::justiciar;

/// The labels of tickets the hub files itself, which are offered whether or not an epic is
/// active. `hub` is on everything the hub files today (`upkeep::filing::HUB_LABEL`); the other
/// labels are the ones tickets filed before it carry, and `justiciar` marks the judge's
/// reports of faults in the system itself.
const HUB_FILED: [&str; 10] = [
    crate::upkeep::filing::HUB_LABEL,
    "regression",
    "improvement",
    "machine",
    "incomplete",
    "cache-audit",
    "graph-repair",
    "fleet",
    "flaky",
    dispatch::JUSTICIAR,
];

/// The label of a ticket set aside for a person, which no machine is offered.
const NEEDS_PERSON: &str = "needs:person";

/// What committed work `ticket` already has ([`SavedWork`]). A landing gate's checks write
/// `land` records with the ticket, so one such record means a worker judged the work complete
/// and started to land it. A freeze can refuse a landing before any checks run. The
/// release marker then records that the saved branch was ready to land.
pub(super) fn saved_work(conn: &Connection, ticket: &Ticket) -> Result<SavedWork> {
    if ticket.metadata.contains_key(REVERTED_KEY) {
        return Ok(SavedWork::Finished);
    }
    if !ticket.metadata.contains_key(super::super::SAVED_BRANCH) {
        return Ok(SavedWork::None);
    }
    if is_landing_retry(ticket) {
        return Ok(SavedWork::Finished);
    }
    let gated = conn
        .query_row(
            "SELECT 1 FROM records WHERE ticket = ?1 AND verb = 'land' LIMIT 1",
            [ticket.id.as_str()],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    Ok(if gated {
        SavedWork::Finished
    } else {
        SavedWork::Unfinished
    })
}

impl Snapshot {
    /// The group a ticket shares workers in: its ancestors, nearest first, through
    /// [`shares::group_of`].
    pub(super) fn group(&self, id: &TicketId) -> Group {
        let ancestors: Vec<(TicketId, Option<u32>)> = self
            .ancestors(id)
            .map(|id| {
                let workers = self.nodes.get(&id).and_then(|n| n.workers);
                (id, workers)
            })
            .collect();
        if ancestors.is_empty()
            && let Some(source) = self.nodes.get(id).and_then(|node| node.source)
            && self.allocations.sources.contains_key(&source)
        {
            return Group::Source(source);
        }
        shares::group_of(&ancestors)
    }

    /// A group's weight of workers, `None` when nobody set one.
    pub(super) fn allocation(&self, group: &Group) -> Option<u32> {
        match group {
            Group::General => self.allocations.general,
            Group::Epic(id) => self.nodes.get(id).and_then(|node| node.workers),
            Group::Source(source) => self.allocations.sources.get(source).copied(),
        }
    }

    /// Automatic dispatch leaves parked tickets and work set aside for a person alone.
    /// A ticket started by name still follows the claim rules. A ticket whose `saved` work is
    /// [`SavedWork::Finished`] is not parked by its group's allocation: zero, or none, stops the group's
    /// new work, but finished work only needs landing and goes stale while it waits.
    pub(super) fn parked(
        &self,
        conn: &Connection,
        ticket: &Ticket,
        group: &Group,
        saved: SavedWork,
        now: Timestamp,
    ) -> Result<Option<&'static str>> {
        if ticket.labels.iter().any(|label| label == NEEDS_PERSON) {
            return Ok(Some("set aside for a person (needs:person)"));
        }
        if super::super::releasing::landing_retry_blocked(ticket, self.landing_freeze.as_ref()) {
            return Ok(Some("its saved landing is paused by the landings freeze"));
        }
        if self.parked_recovery.as_ref() == Some(&ticket.id) {
            return Ok(Some(
                "upkeep is waiting for tip verification to move master",
            ));
        }
        if justiciar::parked_master_lag(conn, ticket, now)? {
            return Ok(Some("upkeep is handling the diagnosed master-lag alert"));
        }
        let regression = self.requirements.is_regression(ticket.id.as_str());
        if regression
            || self.tip_blockers.contains(ticket.id.as_str())
            || ticket
                .labels
                .iter()
                .any(|label| label == dispatch::JUSTICIAR)
        {
            return Ok(None);
        }
        if ticket.allocation == Some(0) {
            return Ok(Some("its allocation is zero"));
        }
        let source = self.nodes.get(&ticket.id).and_then(|node| node.source);
        if source.is_some_and(|source| self.allocations.sources.get(&source) == Some(&0)) {
            return Ok(Some("its automated source has allocation zero"));
        }
        let allocation = self.allocation(group);
        if saved == SavedWork::Finished {
            return Ok(None);
        }
        if allocation == Some(0) {
            return Ok(Some(match group {
                Group::General => "the general pool has allocation zero",
                Group::Epic(_) => "its epic has allocation zero",
                Group::Source(_) => "its automated source has allocation zero",
            }));
        }
        let filed_by_hub = ticket.metadata.contains_key(REVERTED_KEY)
            || ticket
                .labels
                .iter()
                .any(|label| HUB_FILED.contains(&label.as_str()));
        Ok(
            (matches!(group, Group::Epic(_)) && allocation.is_none() && !filed_by_hub)
                .then_some("its epic has no allocation, so the pool is never offered it"),
        )
    }

    /// Each group's share, cap, ready tickets and tickets in progress or reserved, across every
    /// machine, for the groups that have a ready ticket. Sorted by group, so the input order that
    /// breaks ties is the same on every request.
    pub(super) fn demand(&self, ready: &[ReadyTicket]) -> Vec<EpicDemand> {
        let mut groups: BTreeMap<Group, EpicDemand> = BTreeMap::new();
        for ticket in ready {
            let group = ticket.epic.clone();
            let cap = match &group {
                Group::Epic(id) => self.cap(id),
                _ => None,
            };
            groups
                .entry(group.clone())
                .or_insert_with(|| EpicDemand {
                    allocation: self.allocation(&group),
                    epic: group,
                    max_workers: cap,
                    ready: 0,
                    held: 0,
                })
                .ready += 1;
        }
        for (id, node) in &self.nodes {
            if (node.in_progress || self.reserved.contains_key(id.as_str()))
                && let Some(demand) = groups.get_mut(&self.group(id))
            {
                demand.held += 1;
            }
        }
        groups.into_values().collect()
    }
}
