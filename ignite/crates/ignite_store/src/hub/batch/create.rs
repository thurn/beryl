//! Creates tickets, their history and their initial dependencies in one batch.

use rusqlite::{OptionalExtension, params, params_from_iter};
use serde_json::{Map, Value, json};

use ignite_core::ids::{MachineId, Seq, SessionId, TicketId};
use ignite_core::protocol::tickets::{Dependency, Status, TicketFields, TicketType};
use ignite_core::time::Timestamp;

use super::epic_dependencies::outer_epic;
use super::{Run, Step, automatic, parse_id, postmortem, quoted, rejected, roots};
use crate::hub::tickets;
use roots::Filer;

/// How long a create's `request_key` makes a retry return the first create's ticket.
const REQUEST_KEY_SECONDS: f64 = 86_400.0;

impl Run<'_> {
    pub(super) fn require_held_review(&self, review: &TicketId) -> Step<()> {
        let Some(ticket) = tickets::load(self.conn, review.as_str())? else {
            return rejected("The cloud session no longer holds its review");
        };
        if ticket.status != Status::InProgress
            || ticket.assignee.as_deref() != Some(self.actor)
            || ticket.session.as_ref().map(SessionId::as_str) != Some(self.actor)
            || ticket.machine.as_ref().map(MachineId::as_str) != Some(self.machine)
            || ticket.landed_at.is_some()
        {
            return rejected("The cloud session no longer holds its review");
        }
        if !ticket.labels.iter().any(|label| label == "review")
            || outer_epic(self.conn, review.as_str())?.is_none()
        {
            return rejected("Only a held review ticket in an epic can wait on a new follow-up");
        }
        Ok(())
    }

    pub(super) fn create(
        &mut self,
        fields: &TicketFields,
        parent: Option<&str>,
        deps: &[Dependency],
        request_key: Option<&str>,
        review: Option<&TicketId>,
    ) -> Step<String> {
        // A retry can return the already linked ticket. An ordinary create's key cannot
        // turn an existing ticket into a follow-up or edit an existing edge.
        let key = request_key.map(|key| match review {
            Some(review) => format!("review-follow-up:{review}:{}:{key}", self.actor),
            None => format!("create:{key}"),
        });
        if let Some(key) = &key
            && let Some(id) = self.created_for(key)?
        {
            return Ok(id);
        }
        let Some(title) = fields.title.clone() else {
            return rejected("A ticket needs a title");
        };
        let defaulted = needs_fleet_by_default(fields);
        let fields = defaulted.as_ref().unwrap_or(fields);
        let mut changes = Self::field_changes(fields, None, None)?;
        Self::allocation_changes(fields, fields.ticket_type.unwrap_or_default(), &mut changes);
        let parent_name = match parent {
            Some(parent) => Some(parent.to_owned()),
            None => fields.parent.clone().flatten().map(String::from),
        };
        tickets::default_workers(fields, parent_name.is_some(), &mut changes);
        let parent = parent_name.map(|name| self.ticket(&name)).transpose()?;
        let meta = fields.ticket_type == Some(TicketType::Meta);
        if meta && parent.is_some() {
            return rejected("A meta-ticket cannot have a parent");
        }
        if meta && fields.every_hours.flatten().is_none() {
            return rejected("A meta-ticket needs a schedule (every_hours)");
        }
        if self.filer == Filer::Ignite {
            let letter = parent.is_none().then(|| self.filer.letter(fields));
            if let Some(why) = automatic::refusal(self.conn, fields, letter, self.now)? {
                return rejected(why);
            }
        }
        let id = match &parent {
            Some(parent) => self.take_child_id(parent)?,
            None => roots::allocate(self.conn, self.filer.letter(fields))?,
        };
        self.seq += 1;
        let ticket = tickets::blank(
            parse_id(&id)?,
            parent.map(|p| p.id),
            title,
            fields.status.unwrap_or_default(),
            self.actor,
            self.now,
            Seq(self.seq),
        );
        let mut row = tickets::to_object(&ticket);
        changes.remove("parent");
        row.extend(changes);
        let columns: Vec<&String> = row.keys().collect();
        self.conn.execute(
            &format!(
                "INSERT INTO tickets ({}) VALUES ({})",
                columns
                    .iter()
                    .map(|c| quoted(c))
                    .collect::<Vec<_>>()
                    .join(", "),
                vec!["?"; columns.len()].join(", ")
            ),
            params_from_iter(row.iter().map(|(k, v)| tickets::sql_value(k, v))),
        )?;
        let change: Map<String, Value> = row
            .iter()
            .map(|(k, v)| (k.clone(), json!([Value::Null, v])))
            .collect();
        self.history(&id, &change)?;
        self.changed.insert(id.clone());
        for dep in deps {
            self.dependency(&id, &dep.on, dep.kind, false)?;
        }
        if ticket.parent.is_some() && ticket.status != Status::Closed {
            self.wait_verify_children(&id)?;
        }
        if let Some(review) = review {
            if ticket.status == Status::Closed {
                return rejected("A review follow-up must be live when filed");
            }
            self.dependency(review.as_str(), &id, None, false)?;
        }
        if let Some(key) = key {
            self.conn.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, json!({"id": id, "at": self.at}).to_string()],
            )?;
        }
        if postmortem::needed(fields) {
            self.file_postmortem(&id, &ticket.title)?;
        }
        Ok(id)
    }

    /// Creates the postmortem of the incident ticket `incident` (see [`postmortem`]). Upkeep's
    /// refusals of automatic filings do not apply to it, because the incident is already filed.
    fn file_postmortem(&mut self, incident: &str, title: &str) -> Step<()> {
        let (fields, wait) = postmortem::ticket(incident, title);
        let filer = std::mem::replace(&mut self.filer, Filer::Person);
        let created = self.create(&fields, None, &[wait], None, None);
        self.filer = filer;
        created.map(drop)
    }

    /// The ticket an earlier create with this request key made, if it was less than a day ago.
    fn created_for(&self, key: &str) -> Step<Option<String>> {
        let saved: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?;
        let Some(saved) = saved.and_then(|text| serde_json::from_str::<Value>(&text).ok()) else {
            return Ok(None);
        };
        let at = saved["at"]
            .as_str()
            .and_then(|at| Timestamp::parse(at).ok());
        Ok(match (saved["id"].as_str(), at) {
            (Some(id), Some(at)) if at.plus_seconds(REQUEST_KEY_SECONDS) > self.now => {
                Some(id.to_owned())
            }
            _ => None,
        })
    }
}

/// Justiciar and incident tickets use private hub data and fleet commands. Give them
/// `needs:fleet` when they name no capability of their own.
fn needs_fleet_by_default(fields: &TicketFields) -> Option<TicketFields> {
    use ignite_core::protocol::tickets::{INCIDENT_LABEL, JUSTICIAR_LABEL};
    let labels = fields.labels.as_deref().unwrap_or_default();
    let emergency = labels
        .iter()
        .any(|label| label == INCIDENT_LABEL || label == JUSTICIAR_LABEL);
    let named = labels
        .iter()
        .any(|label| label.starts_with(ignite_core::needs::NEEDS_PREFIX));
    if !emergency || named {
        return None;
    }
    let mut defaulted = fields.clone();
    defaulted
        .labels
        .get_or_insert_with(Vec::new)
        .push(ignite_core::needs::Capability::new("fleet").label());
    Some(defaulted)
}
