//! `GET /ledger?hours=<n>`: the fleet's accounts over the last `n` hours (24 when absent), for
//! the vizier and anyone else who balances the pool's work. The reply is
//! `{"hours": n, "parts": [{"name", "title", "lines", "data"}]}` with five parts in this order:
//!
//! - `mix`: per class of ticket, worker-hours, dollars, tickets landed and tickets closed with
//!   nothing landed.
//! - `standalone`: the tickets with no parent that nobody holds, oldest first, with their state.
//! - `filers`: automatic tickets by kind, filed and closed with nothing landed.
//! - `costly`: the ten tickets that cost the most.
//! - `quality`: landings, repairs per 100 landings, reverts and what repairs cost.
//!
//! A ticket's class is the first that applies: `round` when its parent is a meta-ticket (a copy
//! of a scheduled ticket); `fault` when it is labelled `justiciar`, `incident` or `hub`; `repair`
//! when it is labelled `regression`, `flaky`, `test-only-regression` or `count-creep`;
//! `epic work` when it has a parent; otherwise `sustaining`. Epics and meta-tickets have none.
//!
//! Dollars and worker-hours come from the `ticket_spend` windows that started in the period,
//! which hold what each machine has posted so far. Worker-hours exclude time segments in the
//! `person` and `idle` groups. Windows without usable time segments use their wall duration.
//! A part whose queries fail is the one line `unavailable: <error>`, and the other parts are
//! still answered.
//!
//! The route only reads, with plain `SELECT`s that never take the write lock, and every query
//! reads `tickets`, `edges`, `ticket_spend`, `ticket_releases` or the `landing_recoveries` view,
//! never the large `records`, `results`, `metrics` or `transcript_lines` tables.

use std::collections::HashMap;

use rusqlite::{Connection, params};
use serde_json::{Value, json};

use ignite_core::time::Timestamp;

use super::{Request, Response};

/// The period when the request names none.
const DEFAULT_HOURS: f64 = 24.0;

/// The classes in the order `mix` lists them.
const CLASSES: [&str; 5] = ["epic work", "sustaining", "repair", "fault", "round"];
const FAULT: [&str; 3] = ["justiciar", "incident", "hub"];
const REPAIR: [&str; 4] = ["regression", "flaky", "test-only-regression", "count-creep"];

// Every query the route makes. `?1` is the hub's time now and `?2` the SQLite modifier that
// moves it back to the period's start, such as `-24 hours`.

/// Every ticket, with whether it was filed, closed and landed in the period.
const TICKETS_SQL: &str = "SELECT id, parent, type, status, labels, title, landed_at, \
        (julianday(?1) - julianday(created_at)) * 24, assignee, allocation, \
        json_extract(metadata, '$.ignite_fault.category') || ' ' || \
        json_extract(metadata, '$.ignite_fault.subject'), \
        julianday(created_at) >= julianday(?1, ?2), \
        julianday(closed_at) >= julianday(?1, ?2), \
        julianday(landed_at) >= julianday(?1, ?2) \
    FROM tickets ORDER BY id";

/// The spend windows that started in the period.
const SPEND_SQL: &str = "SELECT ticket, (julianday(end) - julianday(start)) * 24, data \
    FROM ticket_spend WHERE julianday(start) >= julianday(?1, ?2) ORDER BY machine, window";

/// Each ticket that depends on an unclosed ticket, and that ticket.
const BLOCKED_SQL: &str = "SELECT e.src, e.dst FROM edges e JOIN tickets b ON b.id = e.dst \
    WHERE b.status != 'closed' AND e.kind IN ('blocks', 'waits-for') ORDER BY e.src, e.dst";

/// How often a ticket was released since its body last changed.
const RELEASES_SQL: &str = "SELECT count(*) FROM ticket_releases WHERE ticket = ?1";

/// The landings reverted in the period.
const REVERTS_SQL: &str = "SELECT count(*) FROM landing_recoveries \
    WHERE julianday(reverted_at) >= julianday(?1, ?2)";

/// The queries, for the test that reads their plans.
#[cfg(test)]
const QUERIES: [&str; 5] = [
    TICKETS_SQL,
    SPEND_SQL,
    BLOCKED_SQL,
    RELEASES_SQL,
    REVERTS_SQL,
];

pub fn handle(conn: &mut Connection, request: &Request, now: Timestamp) -> Option<Response> {
    if request.path != "/ledger" {
        return None;
    }
    let response = if request.method == "GET" {
        match request.param("hours").map(str::parse::<f64>) {
            None => Response::json(200, &ledger(conn, DEFAULT_HOURS, now)),
            Some(Ok(hours)) if hours.is_finite() && hours > 0.0 => {
                Response::json(200, &ledger(conn, hours, now))
            }
            Some(_) => failure(400, "hours must be a positive number"),
        }
    } else {
        failure(405, "use GET for the ledger")
    };
    Some(response.with_header("Cache-Control", "no-store".to_owned()))
}

/// The whole reply for the last `hours` hours before `now`.
pub fn ledger(conn: &Connection, hours: f64, now: Timestamp) -> Value {
    let period = Period {
        now: now.to_string(),
        since: format!("-{hours} hours"),
    };
    let tickets = load_tickets(conn, &period).map_err(|e| e.to_string());
    let spend = load_spend(conn, &period).map_err(|e| e.to_string());
    let both = || -> Result<(&Tickets, &Spend), String> {
        Ok((
            tickets.as_ref().map_err(Clone::clone)?,
            spend.as_ref().map_err(Clone::clone)?,
        ))
    };
    let parts = [
        part("mix", &title("mix", hours), both().map(|(t, s)| mix(t, s))),
        part(
            "standalone",
            "standalone tickets nobody holds, oldest first",
            tickets
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|t| standalone(conn, t)),
        ),
        part(
            "filers",
            &title("filers", hours),
            both().map(|(t, s)| filers(t, s)),
        ),
        part(
            "costly",
            &title("costly", hours),
            both().and_then(|(t, s)| costly(conn, t, s)),
        ),
        part(
            "quality",
            &title("quality", hours),
            both().and_then(|(t, s)| quality(conn, &period, t, s)),
        ),
    ];
    json!({ "hours": hours, "parts": parts })
}

/// The time bounds every query shares: SQLite's `julianday(now, since)` is the period's start.
struct Period {
    now: String,
    since: String,
}

/// The heading the vizier's script printed above each part, which says what its columns are.
fn title(name: &str, hours: f64) -> String {
    match name {
        "mix" => {
            format!("last {hours} h: worker-hours, dollars, landed, closed with nothing landed")
        }
        "filers" => format!(
            "automatic tickets by kind, last {hours} h: filed, closed with nothing landed, dollars"
        ),
        "costly" => format!("the ten tickets that cost the most, last {hours} h"),
        _ => format!("last {hours} h"),
    }
}

type Lines = (Vec<String>, Value);

fn part(name: &str, title: &str, answer: Result<Lines, String>) -> Value {
    let (lines, data) =
        answer.unwrap_or_else(|error| (vec![format!("unavailable: {error}")], Value::Null));
    json!({ "name": name, "title": title, "lines": lines, "data": data })
}

/// One ticket as the parts read it.
struct Ticket {
    id: String,
    parent: Option<String>,
    kind: String,
    status: String,
    labels: Vec<String>,
    title: String,
    landed: bool,
    age_hours: f64,
    assignee: Option<String>,
    allocation: Option<i64>,
    /// `metadata.ignite_fault.category` and `subject`, for a ticket Ignite filed.
    fault: Option<String>,
    in_period: InPeriod,
}

/// What happened to a ticket in the period.
struct InPeriod {
    filed: bool,
    closed: bool,
    landed: bool,
}

struct Tickets {
    all: Vec<Ticket>,
    /// Each ticket's class, for every ticket that is not an epic or meta-ticket.
    class: HashMap<String, &'static str>,
}

impl Tickets {
    fn of_class<'t>(&'t self, class: &'t str) -> impl Iterator<Item = &'t Ticket> {
        self.all
            .iter()
            .filter(move |t| self.class.get(&t.id).copied() == Some(class))
    }
}

fn load_tickets(conn: &Connection, period: &Period) -> rusqlite::Result<Tickets> {
    let mut statement = conn.prepare(TICKETS_SQL)?;
    let nonempty = |text: Option<String>| text.filter(|t| !t.is_empty());
    let all = statement
        .query_map(params![period.now, period.since], |row| {
            let labels: String = row.get(4)?;
            Ok(Ticket {
                id: row.get(0)?,
                parent: nonempty(row.get(1)?),
                kind: row.get(2)?,
                status: row.get(3)?,
                labels: serde_json::from_str(&labels).unwrap_or_default(),
                title: row.get(5)?,
                landed: nonempty(row.get(6)?).is_some(),
                age_hours: row.get::<_, Option<f64>>(7)?.unwrap_or(0.0),
                assignee: nonempty(row.get(8)?),
                allocation: row.get(9)?,
                fault: nonempty(row.get(10)?),
                in_period: InPeriod {
                    filed: row.get::<_, Option<bool>>(11)?.unwrap_or(false),
                    closed: row.get::<_, Option<bool>>(12)?.unwrap_or(false),
                    landed: row.get::<_, Option<bool>>(13)?.unwrap_or(false),
                },
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let kind: HashMap<&str, &str> = all
        .iter()
        .map(|t| (t.id.as_str(), t.kind.as_str()))
        .collect();
    let class = all
        .iter()
        .filter(|t| !is_container(t))
        .map(|t| {
            let parent_kind = t.parent.as_deref().and_then(|p| kind.get(p).copied());
            let labelled = |set: &[&str]| t.labels.iter().any(|l| set.contains(&l.as_str()));
            let class = if parent_kind == Some("meta") {
                "round"
            } else if labelled(&FAULT) {
                "fault"
            } else if labelled(&REPAIR) {
                "repair"
            } else if t.parent.is_some() {
                "epic work"
            } else {
                "sustaining"
            };
            (t.id.clone(), class)
        })
        .collect();
    Ok(Tickets { all, class })
}

fn is_container(ticket: &Ticket) -> bool {
    ticket.kind == "epic" || ticket.kind == "meta"
}

/// Dollars and worker-hours by ticket, from the windows that started in the period, in the
/// order each ticket first appears.
struct Spend {
    order: Vec<String>,
    dollars: HashMap<String, f64>,
    hours: HashMap<String, f64>,
}

impl Spend {
    fn dollars(&self, ticket: &str) -> f64 {
        self.dollars.get(ticket).copied().unwrap_or(0.0)
    }

    fn hours(&self, ticket: &str) -> f64 {
        self.hours.get(ticket).copied().unwrap_or(0.0)
    }
}

fn load_spend(conn: &Connection, period: &Period) -> rusqlite::Result<Spend> {
    let mut statement = conn.prepare(SPEND_SQL)?;
    let mut spend = Spend {
        order: Vec::new(),
        dollars: HashMap::new(),
        hours: HashMap::new(),
    };
    let rows = statement.query_map(params![period.now, period.since], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<f64>>(1)?.unwrap_or(0.0),
            row.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (ticket, wall_hours, data) = row?;
        let window: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
        let hours = worker_hours(&window).unwrap_or(wall_hours);
        // `ignite_store::hub::ticket_spend` keeps a window as posted; its dollar segments each
        // carry their dollars in `d`.
        let dollars: f64 = window
            .get("dollars")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|segment| segment.get("d").and_then(Value::as_f64))
            .sum();
        if !spend.dollars.contains_key(&ticket) {
            spend.order.push(ticket.clone());
        }
        *spend.dollars.entry(ticket.clone()).or_default() += dollars;
        *spend.hours.entry(ticket).or_default() += hours;
    }
    Ok(spend)
}

fn worker_hours(window: &Value) -> Option<f64> {
    window
        .get("time")?
        .as_array()?
        .iter()
        .filter_map(|segment| {
            let group = segment.get("g")?.as_str()?;
            let seconds = segment.get("s")?.as_f64()?;
            if group.is_empty() || seconds < 0.0 {
                return None;
            }
            // A window with only waits still has usable segments and contributes zero hours.
            Some(if matches!(group, "person" | "idle") {
                0.0
            } else {
                seconds
            })
        })
        .reduce(|total, seconds| total + seconds)
        .map(|seconds| seconds / 3600.0)
}

fn mix(tickets: &Tickets, spend: &Spend) -> Lines {
    let mut lines = Vec::new();
    let mut data = Vec::new();
    for class in CLASSES {
        let (mut hours, mut dollars, mut landed, mut nothing) = (0.0, 0.0, 0, 0);
        for ticket in tickets.of_class(class) {
            hours += spend.hours(&ticket.id);
            dollars += spend.dollars(&ticket.id);
            landed += usize::from(ticket.in_period.landed);
            nothing += usize::from(ticket.in_period.closed && !ticket.landed);
        }
        lines.push(format!(
            "{class:11} {hours:7.1} h  ${dollars:8.0}  {landed:4} landed  {nothing:4} closed with nothing landed"
        ));
        data.push(json!({
            "class": class, "hours": hours, "dollars": dollars,
            "landed": landed, "closed_with_nothing_landed": nothing,
        }));
    }
    (lines, Value::Array(data))
}

fn standalone(conn: &Connection, tickets: &Tickets) -> Result<Lines, String> {
    // What blocks each ticket: an unclosed ticket it depends on.
    let mut statement = conn.prepare(BLOCKED_SQL).map_err(|e| e.to_string())?;
    let blocked: HashMap<String, String> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .and_then(Iterator::collect)
        .map_err(|e| e.to_string())?;
    let mut alone: Vec<&Ticket> = tickets
        .all
        .iter()
        .filter(|t| {
            t.parent.is_none()
                && !is_container(t)
                && (t.status == "open" || t.status == "pending_approval")
                && t.assignee.is_none()
        })
        .collect();
    alone.sort_by(|a, b| b.age_hours.total_cmp(&a.age_hours));
    let mut lines = Vec::new();
    let mut data = Vec::new();
    for ticket in alone {
        let state = if ticket.labels.iter().any(|l| l == "needs:person") {
            "needs person".to_owned()
        } else if let Some(blocker) = blocked.get(&ticket.id) {
            format!("blocked by {blocker}")
        } else if ticket.status != "open" {
            "pending approval".to_owned()
        } else {
            "ready".to_owned()
        };
        let pins = ticket
            .labels
            .iter()
            .filter(|l| l.starts_with("machine:") || l.starts_with("provider:"))
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ");
        // An absent allocation is the default of 100; zero is a parked ticket and stays zero.
        let allocation = ticket.allocation.unwrap_or(100);
        let title: String = ticket.title.chars().take(60).collect();
        lines.push(format!(
            "{:8} {:6.1} h  {state:18} alloc {allocation:4}  {pins:16} {title}",
            ticket.id, ticket.age_hours
        ));
        data.push(json!({
            "ticket": ticket.id, "age_hours": ticket.age_hours, "state": state,
            "allocation": allocation, "pins": pins, "title": ticket.title,
        }));
    }
    Ok((lines, Value::Array(data)))
}

fn filers(tickets: &Tickets, spend: &Spend) -> Lines {
    let mut order: Vec<String> = Vec::new();
    let mut kinds: HashMap<String, (usize, usize, f64)> = HashMap::new();
    for ticket in &tickets.all {
        let Some(fault) = &ticket.fault else { continue };
        if !(ticket.in_period.filed || ticket.in_period.closed) {
            continue;
        }
        // The kind is the category and the subject up to its first `:` or `@`, which drops
        // what differs between tickets of one kind, such as a check's name or a commit.
        let head = fault.split(':').next().unwrap_or_default();
        let kind: String = head
            .split('@')
            .next()
            .unwrap_or_default()
            .chars()
            .take(40)
            .collect();
        let entry = kinds.entry(kind.clone()).or_insert_with(|| {
            order.push(kind);
            (0, 0, 0.0)
        });
        entry.0 += usize::from(ticket.in_period.filed);
        entry.1 += usize::from(ticket.in_period.closed && !ticket.landed);
        entry.2 += spend.dollars(&ticket.id);
    }
    let mut ranked: Vec<(String, (usize, usize, f64))> = order
        .into_iter()
        .map(|kind| {
            let counts = kinds[&kind];
            (kind, counts)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.2.total_cmp(&a.1.2).then(b.1.0.cmp(&a.1.0)));
    ranked.truncate(12);
    let lines = ranked
        .iter()
        .map(|(kind, (filed, nothing, cost))| {
            format!(
                "{kind:40} {filed:4} filed  {nothing:4} closed with nothing landed  ${cost:7.0}"
            )
        })
        .collect();
    let data = ranked
        .iter()
        .map(|(kind, (filed, nothing, cost))| {
            json!({"kind": kind, "filed": filed, "closed_with_nothing_landed": nothing, "dollars": cost})
        })
        .collect();
    (lines, Value::Array(data))
}

fn costly(conn: &Connection, tickets: &Tickets, spend: &Spend) -> Result<Lines, String> {
    let mut ranked: Vec<&String> = spend.order.iter().collect();
    // A stable sort, so tickets that cost the same keep the order they first appeared in.
    ranked.sort_by(|a, b| spend.dollars(b).total_cmp(&spend.dollars(a)));
    ranked.truncate(10);
    let mut count_releases = conn.prepare(RELEASES_SQL).map_err(|e| e.to_string())?;
    let titles: HashMap<&str, &str> = tickets
        .all
        .iter()
        .map(|t| (t.id.as_str(), t.title.as_str()))
        .collect();
    let mut lines = Vec::new();
    let mut data = Vec::new();
    for ticket in ranked {
        let released: i64 = count_releases
            .query_row([ticket], |row| row.get(0))
            .map_err(|e| e.to_string())?;
        let class = tickets.class.get(ticket).copied().unwrap_or("?");
        let title = titles.get(ticket.as_str()).copied().unwrap_or_default();
        let (dollars, hours) = (spend.dollars(ticket), spend.hours(ticket));
        let short: String = title.chars().take(50).collect();
        lines.push(format!(
            "{ticket:12} ${dollars:6.0} {hours:5.1} h  {released} releases  {class:10} {short}"
        ));
        data.push(json!({
            "ticket": ticket, "dollars": dollars, "hours": hours, "releases": released,
            "class": class, "title": title,
        }));
    }
    Ok((lines, Value::Array(data)))
}

fn quality(
    conn: &Connection,
    period: &Period,
    tickets: &Tickets,
    spend: &Spend,
) -> Result<Lines, String> {
    let landed = tickets.all.iter().filter(|t| t.in_period.landed).count();
    // A repair filed in the period that landed a fix or is still open is a bug the gate let by.
    let repairs = tickets
        .of_class("repair")
        .filter(|t| t.in_period.filed && (t.landed || t.status != "closed"))
        .count();
    let reverts: i64 = conn
        .query_row(REVERTS_SQL, params![period.now, period.since], |row| {
            row.get(0)
        })
        .map_err(|e| e.to_string())?;
    // Folded from zero: an empty `sum` of floats is -0, which prints as `$-0`.
    let dollars = tickets
        .of_class("repair")
        .map(|t| spend.dollars(&t.id))
        .fold(0.0, |total, d| total + d);
    // A period with no landings or no repairs divides by one, so it shows zero.
    let per_100 = 100.0 * repairs as f64 / landed.max(1) as f64;
    let each = dollars / repairs.max(1) as f64;
    let line = format!(
        "{landed} landings, {repairs} repair tickets that landed a fix or are still open \
         ({per_100:.1} per 100 landings), {reverts} reverts, ${dollars:.0} on repairs (${each:.0} each)"
    );
    let data = json!({
        "landings": landed, "repairs": repairs, "repairs_per_100_landings": per_100,
        "reverts": reverts, "repair_dollars": dollars, "dollars_per_repair": each,
    });
    Ok((vec![line], data))
}

fn failure(status: u16, error: &str) -> Response {
    Response::json(status, &json!({ "error": error }))
}

#[cfg(test)]
#[path = "ledger_tests.rs"]
mod tests;
