//! The emergency pause (see `ignite_core::protocol::emergency`), kept as one JSON value in the
//! `meta` table, with each change to it appended to `emergency_history`.

use rusqlite::{Connection, OptionalExtension, params};

use ignite_core::ids::{SessionId, TicketId};
use ignite_core::protocol::emergency::{
    self, Emergency, EmergencyChange, EmergencyEvent, EmergencyScope, has_emergency_label,
};
use ignite_core::protocol::tickets::Status;
use ignite_core::time::Timestamp;

use crate::{Result, StoreError};

use super::tickets;

/// The `meta` key that holds the emergency.
const KEY: &str = "emergency";

/// The emergency stored, whether or not it has lapsed.
pub fn stored(conn: &Connection) -> Result<Option<Emergency>> {
    let value: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [KEY], |row| {
            row.get(0)
        })
        .optional()?;
    value
        .map(|json| {
            serde_json::from_str(&json)
                .map_err(|e| StoreError::Invalid(format!("the stored emergency: {e}")))
        })
        .transpose()
}

/// The emergency in force at `now`: none once it has lapsed.
pub fn in_force(conn: &Connection, now: Timestamp) -> Result<Option<Emergency>> {
    Ok(stored(conn)?.filter(|e| e.active(now)))
}

/// The active emergency that pauses worker hand-offs, if any.
pub fn dispatch_hold(conn: &Connection, now: Timestamp) -> Result<Option<Emergency>> {
    Ok(in_force(conn, now)?.filter(|e| e.scope == EmergencyScope::All))
}

/// Applies `change` at `now` and returns the emergency it leaves, `None` once it has ended. Only
/// the session holding an incident or justiciar ticket may declare an emergency for it, or adopt
/// one onto it. A change the rules refuse is [`StoreError::Rejected`].
pub fn change(
    conn: &Connection,
    change: &EmergencyChange,
    now: Timestamp,
) -> Result<Option<Emergency>> {
    let tx = conn.unchecked_transaction()?;
    let claim = match change {
        EmergencyChange::Declare {
            ticket,
            session,
            machine,
            ..
        }
        | EmergencyChange::Adopt {
            ticket,
            session,
            machine,
        } => Some((ticket, session, machine)),
        EmergencyChange::Allow { .. } | EmergencyChange::End { .. } => None,
    };
    if let Some((ticket, session, machine)) = claim
        && !tickets::load(&tx, ticket.as_str())?.is_some_and(|held| {
            held.status == Status::InProgress
                && held.session.as_ref() == Some(session)
                && held.machine.as_ref() == Some(machine)
                && has_emergency_label(&held.labels)
        })
    {
        let what = match change {
            EmergencyChange::Adopt { .. } => "adopt an emergency onto it",
            _ => "declare an emergency for it",
        };
        return Err(StoreError::Rejected(format!(
            "only a session holding an in-progress incident or justiciar ticket may {what}. \
             {session} does not hold such a claim on {ticket} from {machine}"
        )));
    }
    let current = stored(&tx)?;
    // Another session may have declared an emergency since the caller declared its own, so
    // only holding the emergency's own ticket lets a caller end it unnamed.
    let holds = match (change, &current) {
        (
            EmergencyChange::End {
                session: Some(session),
                ..
            },
            Some(current),
        ) => tickets::load(&tx, current.ticket.as_str())?.is_some_and(|held| {
            held.status == Status::InProgress && held.session.as_ref() == Some(session)
        }),
        _ => false,
    };
    let event = event(change, current.as_ref(), now);
    let next = emergency::apply(current, change, now, holds).map_err(StoreError::Rejected)?;
    match &next {
        Some(next) => write(&tx, next)?,
        None => clear(&tx)?,
    }
    // An `end` with no emergency in force changed nothing, so it leaves no row.
    if let Some(mut event) = event {
        if event.ticket.is_none() {
            event.ticket = next.as_ref().map(|n| n.ticket.clone());
        }
        append(&tx, &event)?;
    }
    tx.commit()?;
    Ok(next)
}

/// Stores `emergency` as given, without the rule of [`change`] that only a session holding an
/// incident or justiciar ticket may declare. Hub upkeep uses it to freeze landings by itself
/// when `master` falls far behind, since no session declares that emergency.
///
/// Upkeep renews its freeze this way on every pass, so only an emergency that was not already
/// stored is added to the history.
pub fn impose(conn: &Connection, emergency: &Emergency) -> Result<()> {
    let before = stored(conn)?;
    write(conn, emergency)?;
    if before
        .is_some_and(|b| b.ticket == emergency.ticket && b.declared_at == emergency.declared_at)
    {
        return Ok(());
    }
    append(
        conn,
        &EmergencyEvent {
            at: emergency.renewed_at,
            kind: "impose".to_owned(),
            ticket: Some(emergency.ticket.clone()),
            session: Some(emergency.session.clone()),
            detail: scope_word(emergency.scope).to_owned(),
        },
    )
}

fn scope_word(scope: EmergencyScope) -> &'static str {
    match scope {
        EmergencyScope::All => "all heavy work",
        EmergencyScope::Landings => "landings only",
    }
}

/// The row `change` adds to the history when applied to `current`, without its ticket when that
/// is the emergency's ticket after the change. `None` for an `end` with nothing to end.
fn event(
    change: &EmergencyChange,
    current: Option<&Emergency>,
    now: Timestamp,
) -> Option<EmergencyEvent> {
    let at = now;
    let (kind, ticket, session, detail): (&str, Option<TicketId>, Option<SessionId>, String) =
        match change {
            EmergencyChange::Declare {
                ticket,
                session,
                scope,
                ..
            } => {
                let renew = current.is_some_and(|c| c.active(now) && &c.ticket == ticket);
                let kind = if renew { "renew" } else { "declare" };
                (
                    kind,
                    Some(ticket.clone()),
                    Some(session.clone()),
                    scope_word(*scope).to_owned(),
                )
            }
            EmergencyChange::Allow { session, allowance } => {
                let detail = match &allowance.verb {
                    Some(verb) => format!("{} ({verb})", allowance.ticket),
                    None => allowance.ticket.to_string(),
                };
                ("allow", None, Some(session.clone()), detail)
            }
            EmergencyChange::Adopt {
                ticket, session, ..
            } => {
                let from = current.map_or_else(String::new, |c| format!("from {}", c.ticket));
                ("adopt", Some(ticket.clone()), Some(session.clone()), from)
            }
            EmergencyChange::End { session, .. } => {
                let ended = current?;
                (
                    "end",
                    Some(ended.ticket.clone()),
                    session.clone(),
                    String::new(),
                )
            }
        };
    Some(EmergencyEvent {
        at,
        kind: kind.to_owned(),
        ticket,
        session,
        detail,
    })
}

fn append(conn: &Connection, event: &EmergencyEvent) -> Result<()> {
    conn.execute(
        "INSERT INTO emergency_history (at, kind, ticket, session, detail) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            event.at.to_string(),
            event.kind,
            event.ticket.as_ref().map(TicketId::as_str),
            event.session.as_ref().map(SessionId::as_str),
            event.detail,
        ],
    )?;
    Ok(())
}

/// The latest `limit` changes to the emergency, oldest first.
pub fn history(conn: &Connection, limit: u32) -> Result<Vec<EmergencyEvent>> {
    let mut stmt = conn.prepare(
        "SELECT at, kind, ticket, session, detail FROM emergency_history \
         ORDER BY seq DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;
    let mut events = Vec::new();
    for row in rows {
        let (at, kind, ticket, session, detail) = row?;
        events.push(EmergencyEvent {
            at: Timestamp::parse(&at)
                .map_err(|e| StoreError::Invalid(format!("emergency history time {at}: {e}")))?,
            kind,
            ticket: ticket.and_then(|t| TicketId::new(t).ok()),
            session: session.and_then(|s| SessionId::new(s).ok()),
            detail,
        });
    }
    events.reverse();
    Ok(events)
}

fn write(conn: &Connection, emergency: &Emergency) -> Result<()> {
    let json = serde_json::to_string(emergency)
        .map_err(|e| StoreError::Invalid(format!("emergency: {e}")))?;
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![KEY, json],
    )?;
    Ok(())
}

/// Ends the emergency for hub upkeep, which no session asked for, and adds the end to the
/// history with `why` as its detail.
pub fn lift(conn: &Connection, why: &str, now: Timestamp) -> Result<()> {
    let ended = stored(conn)?;
    clear(conn)?;
    if let Some(ended) = ended {
        append(
            conn,
            &EmergencyEvent {
                at: now,
                kind: "end".to_owned(),
                ticket: Some(ended.ticket),
                session: None,
                detail: why.to_owned(),
            },
        )?;
    }
    Ok(())
}

/// Ends the emergency, as `ignite emergency end` does, without adding to the history.
pub fn clear(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM meta WHERE key = ?1", [KEY])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::open_in_memory;
    use ignite_core::ids::{MachineId, SessionId, TicketId};
    use ignite_core::protocol::emergency::EMERGENCY_LASTS_S;

    #[test]
    fn an_emergency_is_kept_until_it_lapses_or_is_cleared() {
        let conn = open_in_memory().unwrap();
        let now = Timestamp::EPOCH;
        assert_eq!(in_force(&conn, now).unwrap(), None);
        conn.execute(
            "INSERT INTO tickets
                (id, title, status, labels, session, machine, created_at, created_by, updated_at, version)
             VALUES ('IP4R7', 'Incident', 'in_progress', '[\"incident\"]', 'local_i', 'm-1',
                     '1970-01-01T00:00:00Z', 'test', '1970-01-01T00:00:00Z', 1)",
            [],
        ).unwrap();
        let declare = EmergencyChange::Declare {
            ticket: TicketId::new("IP4R7").unwrap(),
            session: SessionId::new("local_i").unwrap(),
            machine: MachineId::new("m-1").unwrap(),
            scope: EmergencyScope::All,
        };
        let declared = change(&conn, &declare, now).unwrap();
        assert_eq!(in_force(&conn, now).unwrap(), declared);
        let lapsed = now.plus_seconds(EMERGENCY_LASTS_S);
        assert_eq!(in_force(&conn, lapsed).unwrap(), None);
        // Declaring again while it is in force renews it, and an end is kept too.
        change(&conn, &declare, now.plus_seconds(60.0)).unwrap();
        let end = EmergencyChange::End {
            session: Some(SessionId::new("local_i").unwrap()),
            ticket: None,
        };
        change(&conn, &end, now.plus_seconds(120.0)).unwrap();
        // Ending it again changes nothing and adds no row.
        change(&conn, &end, now.plus_seconds(180.0)).unwrap();
        let kept: Vec<(String, Option<String>, Timestamp)> = history(&conn, 10)
            .unwrap()
            .into_iter()
            .map(|e| (e.kind, e.session.map(|s| s.to_string()), e.at))
            .collect();
        let by = Some("local_i".to_owned());
        assert_eq!(
            kept,
            vec![
                ("declare".to_owned(), by.clone(), now),
                ("renew".to_owned(), by.clone(), now.plus_seconds(60.0)),
                ("end".to_owned(), by, now.plus_seconds(120.0)),
            ]
        );
        clear(&conn).unwrap();
        assert_eq!(stored(&conn).unwrap(), None);
    }
}
