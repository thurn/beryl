//! Whether any declared machine or the cloud could ever take a ticket, for the ticket routes,
//! stuck-epic upkeep, `ignite ticket show` and the dashboard's Available page.
//!
//! The ticket's requirements are built as dispatch builds them for a ready ticket (the families
//! its named files bring in or its check-repair data names, its `needs_os`, its effective pins
//! and its capability needs), so the answer matches what dispatch would do with every machine
//! free. [`ignite_core::placeable::unplaceable`] then tests them against every registered
//! machine in any state and against `[pool.cloud]`.

use std::collections::HashMap;

use rusqlite::Connection;

use ignite_core::config::Os;
use ignite_core::ids::TicketId;
use ignite_core::placeable::{self, CloudCapability, DeclaredMachine, Fleet};
use ignite_core::protocol::cloud::CloudProvider;
use ignite_core::protocol::tickets::{Status, Ticket, TicketType};
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::{fleet, tickets};

use super::super::families::{self, routing::CLOUD_MACHINE};
use super::{Snapshot, landed_files, pins, resolved_files};

/// The label of a ticket set aside for a person. A person takes it, so it is never refused.
pub const NEEDS_PERSON: &str = "needs:person";

const CLOUD_PROVIDERS: [&str; 2] = [
    CloudProvider::Claude.as_str(),
    CloudProvider::Codex.as_str(),
];

struct Machine {
    name: String,
    os: Os,
    families: Vec<String>,
    offers: Option<Vec<String>>,
    providers: Vec<String>,
}

struct Cloud {
    families: Vec<String>,
    refuse_paths: Vec<String>,
    offers: Option<Vec<String>>,
}

/// The fleet as the placement test sees it, loaded once for any number of tickets.
pub struct Placement {
    snapshot: Snapshot,
    landed: Vec<String>,
    machines: Vec<Machine>,
    cloud: Option<Cloud>,
}

impl Placement {
    pub fn load(conn: &Connection, now: Timestamp) -> Result<Self> {
        let snapshot = Snapshot::load(conn, now)?;
        let routing = &snapshot.requirements.routing;
        let machines = fleet::machines(conn)?
            .into_iter()
            .filter_map(|machine| {
                let os = [Os::Macos, Os::Windows, Os::Linux]
                    .into_iter()
                    .find(|os| os.as_str() == machine.os)?;
                Some(Machine {
                    os,
                    families: serde_json::from_str(&machine.families).unwrap_or_default(),
                    offers: routing.offers(&machine.name),
                    providers: serde_json::from_str(&machine.cli_apps).unwrap_or_default(),
                    name: machine.name,
                })
            })
            .collect();
        let cloud = match &routing.cloud {
            Some(pool) => {
                let platforms = families::platforms(conn)?;
                Some(Cloud {
                    families: pool.families(platforms.iter().map(|(n, p)| (n.as_str(), p))),
                    refuse_paths: pool.refuse_paths.clone(),
                    offers: routing.offers(CLOUD_MACHINE),
                })
            }
            None => None,
        };
        Ok(Self {
            landed: landed_files(conn)?,
            snapshot,
            machines,
            cloud,
        })
    }

    /// Whether the hub knows no machine and no `[pool.cloud]`, so that there is nothing to judge
    /// a ticket against.
    pub fn declares_nothing(&self) -> bool {
        self.machines.is_empty() && self.cloud.is_none()
    }

    /// Why no declared machine nor the cloud could ever take ticket `id`, or `None` when one
    /// could, when the ticket is exempt ([`exempt`]) or when there is no such ticket.
    pub fn refusal(
        &self,
        conn: &Connection,
        id: &TicketId,
        now: Timestamp,
    ) -> Result<Option<String>> {
        let Some(mut ticket) = tickets::load(conn, id.as_str())? else {
            return Ok(None);
        };
        if exempt(&ticket) {
            return Ok(None);
        }
        pins::add_inherited_model_labels(conn, &mut ticket)?;
        let pins = pins::effective(conn, &ticket, &self.snapshot.heard, now)?;
        let mut memo = HashMap::new();
        let mut ready =
            self.snapshot
                .ready_ticket(ticket.clone(), pins, &[], &self.landed, &mut memo, now);
        let resolved = resolved_files(&ready.files, &self.landed);
        let text = format!("{}\n{}", ticket.body, ticket.acceptance);
        ready.needs = self
            .snapshot
            .requirements
            .needs(conn, id, &resolved, &text)?;
        let machines: Vec<DeclaredMachine<'_>> = self
            .machines
            .iter()
            .map(|machine| DeclaredMachine {
                name: &machine.name,
                os: machine.os,
                families: &machine.families,
                offers: machine.offers.as_deref(),
                providers: &machine.providers,
            })
            .collect();
        let fleet = Fleet {
            machines: &machines,
            cloud: self.cloud.as_ref().map(|cloud| CloudCapability {
                name: CLOUD_MACHINE,
                families: &cloud.families,
                refuse_paths: &cloud.refuse_paths,
                offers: cloud.offers.as_deref(),
                providers: &CLOUD_PROVIDERS,
            }),
        };
        let requirements = &self.snapshot.requirements;
        let source = |family: &str| requirements.family_source(&ticket, family, &resolved);
        Ok(placeable::unplaceable(&ready, source, &fleet))
    }
}

/// Whether the placement test skips the ticket: it is closed, it is an epic or milestone (a
/// container, never worked itself), or it is labeled `needs:person`, so a person takes it.
pub fn exempt(ticket: &Ticket) -> bool {
    ticket.status == Status::Closed
        || matches!(ticket.ticket_type, TicketType::Epic | TicketType::Milestone)
        || ticket.labels.iter().any(|label| label == NEEDS_PERSON)
}
