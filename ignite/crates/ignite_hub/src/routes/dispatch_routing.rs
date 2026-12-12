//! Which machines offer which capabilities, and which capabilities a ticket needs, for dispatch
//! (see [`ignite_core::needs`]).
//!
//! The hub's private listener publishes the parts of `ignite.toml` this needs when it starts:
//! `[capabilities]`, each machine's `lacks`, and `[pool.cloud]`. Dispatch reads them back in its
//! own transaction, as it reads the published check families (`dispatch_families.rs`), so a
//! request never depends on the process that answers it.

use std::collections::{BTreeMap, HashMap};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use ignite_core::config::{Capabilities, CloudPool, Config};
use ignite_core::ids::TicketId;
use ignite_core::needs::{Need, command_need, effective_needs};
use ignite_store::{Result, StoreError};

const KEY: &str = "dispatch_routing";

/// The name dispatch gives the cloud pseudo-machine: what a `machine:` pin names to send a
/// ticket only to the cloud, and the machine its reservations are recorded for.
pub const CLOUD_MACHINE: &str = "cloud";

/// The published capability tables.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Routing {
    pub capabilities: Capabilities,
    /// Each `[machine]` table's `lacks`, by the machine's name in lower case.
    #[serde(default)]
    pub lacks: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud: Option<CloudPool>,
}

impl Routing {
    pub fn from_config(config: &Config) -> Self {
        Self {
            capabilities: config.capabilities.clone(),
            lacks: config
                .machine
                .iter()
                .filter(|(_, machine)| !machine.lacks.is_empty())
                .map(|(name, machine)| (name.to_ascii_lowercase(), machine.lacks.clone()))
                .collect(),
            cloud: config.pool.cloud.clone(),
        }
    }

    /// Stores the tables for dispatch, replacing what was published before.
    pub fn publish(&self, conn: &Connection) -> Result<()> {
        let json =
            serde_json::to_string(self).map_err(|error| StoreError::Invalid(error.to_string()))?;
        conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value WHERE value != excluded.value",
            params![KEY, json],
        )?;
        Ok(())
    }

    /// The published tables, or none (every machine offers everything) before any publish.
    pub fn load(conn: &Connection) -> Result<Self> {
        let raw: Option<String> = conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [KEY], |row| {
                row.get(0)
            })
            .optional()?;
        raw.as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|error| StoreError::Invalid(error.to_string()))
            .map(Option::unwrap_or_default)
    }

    /// The capabilities the machine named `name` offers: for the cloud exactly its `offers`,
    /// and for a fleet machine every declared capability except those it lacks. `None` when no
    /// capability is declared, which offers everything.
    pub fn offers(&self, name: &str) -> Option<Vec<String>> {
        if self.capabilities.names.is_empty() {
            return None;
        }
        if name.eq_ignore_ascii_case(CLOUD_MACHINE) {
            return Some(self.cloud.iter().flat_map(|c| c.offers.clone()).collect());
        }
        let lacks = self.lacks.get(&name.to_ascii_lowercase());
        Some(
            self.capabilities
                .names
                .keys()
                .filter(|name| !lacks.is_some_and(|lacks| lacks.contains(name)))
                .cloned()
                .collect(),
        )
    }

    /// The ticket `id`'s effective needs: its own and its nearest ancestors' `needs:` labels,
    /// then the capabilities `[capabilities.paths]` derives from `files`, then the need of a
    /// command its body and acceptance (`text`) name that a cloud session is refused
    /// ([`command_need`]).
    pub fn needs(
        &self,
        conn: &Connection,
        id: &TicketId,
        files: &[String],
        text: &str,
    ) -> Result<Vec<Need>> {
        if self.capabilities.names.is_empty() {
            return Ok(Vec::new());
        }
        let chain = chain(conn, id)?;
        let mut needs = effective_needs(
            id,
            |ticket| chain.get(ticket).cloned(),
            files,
            &self.capabilities,
        );
        if let Some(need) = command_need(id, text, &self.capabilities)
            && !needs
                .iter()
                .any(|known| known.capability == need.capability)
        {
            needs.push(need);
        }
        Ok(needs)
    }
}

/// Each ticket's parent and labels.
type Chain = HashMap<TicketId, (Option<TicketId>, Vec<String>)>;

/// The parent and labels of `id` and each of its ancestors, stopping at a cycle or an unknown
/// ticket.
fn chain(conn: &Connection, id: &TicketId) -> Result<Chain> {
    let mut lookup = conn.prepare_cached("SELECT parent, labels FROM tickets WHERE id = ?1")?;
    let mut found = HashMap::new();
    let mut current = Some(id.clone());
    while let Some(ticket) = current.take() {
        if found.contains_key(&ticket) {
            break;
        }
        let row: Option<(Option<String>, String)> = lookup
            .query_row([ticket.as_str()], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?;
        let Some((parent, labels)) = row else {
            break;
        };
        let labels: Vec<String> = serde_json::from_str(&labels)
            .map_err(|error| StoreError::Invalid(format!("labels on {ticket}: {error}")))?;
        let parent = parent
            .map(|parent| parent.parse::<TicketId>())
            .transpose()
            .map_err(|error| StoreError::Invalid(error.to_string()))?;
        current.clone_from(&parent);
        found.insert(ticket, (parent, labels));
    }
    Ok(found)
}
