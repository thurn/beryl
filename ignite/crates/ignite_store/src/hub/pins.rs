//! Ticket pins, and the tier and effort labels, each resolved independently through the
//! ticket's ancestors.

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension};

use ignite_core::pins::{ModelLabels, Pins, from_labels};

use crate::{Result, StoreError};

/// Finds each pin on the ticket or its closest ancestor with a label of that kind.
pub fn of(conn: &Connection, ticket: &str) -> Result<Pins> {
    of_excluding(conn, ticket, None)
}

/// Finds the pins while ignoring one routing label on the ticket itself.
pub fn of_excluding(conn: &Connection, ticket: &str, label: Option<&str>) -> Result<Pins> {
    let mut pins = Pins::default();
    let mut label = label;
    walk(conn, ticket, |mut labels| {
        if let Some(label) = label.take() {
            labels.retain(|value| value != label);
        }
        let own = from_labels(&labels);
        pins.machine = pins.machine.take().or(own.machine);
        pins.provider = pins.provider.take().or(own.provider);
        pins.machine.is_some() && pins.provider.is_some()
    })?;
    Ok(pins)
}

/// Finds the `tier:` and `effort:` labels on the ticket or its closest ancestor with a label of
/// that kind, so that an untiered ticket under a tiered epic runs on the epic's tier.
pub fn model_labels(conn: &Connection, ticket: &str) -> Result<ModelLabels> {
    let mut found = ModelLabels::default();
    walk(conn, ticket, |labels| {
        let own = ModelLabels::from_labels(&labels);
        found.tier = found.tier.take().or(own.tier);
        found.effort = found.effort.take().or(own.effort);
        found.tier.is_some() && found.effort.is_some()
    })?;
    Ok(found)
}

/// Calls `visit` with the labels of the ticket and then of each ancestor, nearest first, until
/// `visit` returns true, the chain ends, or it reaches a ticket it has already visited.
fn walk(conn: &Connection, ticket: &str, mut visit: impl FnMut(Vec<String>) -> bool) -> Result<()> {
    let mut seen = HashSet::new();
    let mut current = Some(ticket.to_owned());
    let mut lookup = conn.prepare_cached("SELECT parent, labels FROM tickets WHERE id = ?1")?;
    while let Some(id) = current.take() {
        let row: Option<(Option<String>, String)> = lookup
            .query_row([&id], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?;
        let Some((parent, labels)) = row else {
            break;
        };
        let labels: Vec<String> = serde_json::from_str(&labels)
            .map_err(|error| StoreError::Invalid(format!("labels on {id}: {error}")))?;
        if visit(labels) || !seen.insert(id) {
            break;
        }
        current = parent;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::open_in_memory;
    use rusqlite::params;

    #[test]
    fn each_pin_and_model_label_comes_from_the_closest_matching_label() {
        let conn = open_in_memory().unwrap();
        for (id, parent, labels) in [
            (
                "T",
                None,
                r#"["machine:host","provider:claude","tier:opus","effort:medium"]"#,
            ),
            ("T.1", Some("T"), r#"["provider:codex"]"#),
            ("T.1.1", Some("T.1"), "[]"),
            ("T.1.2", Some("T.1"), r#"["machine:other","tier:light"]"#),
        ] {
            conn.execute(
                "INSERT INTO tickets (id, parent, title, created_at, created_by, updated_at, version, labels) \
                 VALUES (?1, ?2, 'test', 'now', 'test', 'now', 0, ?3)",
                params![id, parent, labels],
            )
            .unwrap();
        }
        assert_eq!(
            of(&conn, "T.1.1").unwrap(),
            Pins {
                machine: Some("host".to_owned()),
                provider: Some("codex".to_owned()),
            }
        );
        assert_eq!(
            of(&conn, "T.1.2").unwrap().machine.as_deref(),
            Some("other")
        );
        assert_eq!(of(&conn, "missing").unwrap(), Pins::default());
        let inherited = model_labels(&conn, "T.1.1").unwrap();
        assert_eq!(inherited.tier.as_deref(), Some("opus"));
        assert_eq!(inherited.effort.as_deref(), Some("medium"));
        let own = model_labels(&conn, "T.1.2").unwrap();
        assert_eq!(own.tier.as_deref(), Some("light"));
        assert_eq!(own.effort.as_deref(), Some("medium"));
    }
}
