//! The `vizier` page: what the vizier is doing and has done. The vizier is the scheduled role
//! that balances the pool's work (`docs/vizier.md`). Each round is a copy of the meta-ticket
//! labelled `vizier`, and the meta-ticket's notes hold the page the last round wrote.
//!
//! The page shows, from the top: the operator's latest comment on the meta-ticket and whether a
//! round has answered it, and the vizier's open proposal; the schedule's state; one row per
//! round; every ticket a round filed, re-weighted or closed; and the notes. A round's actions
//! are the changelog entries its session wrote between claiming and closing the round, so the
//! vizier reports nothing beyond what it already does.
// Pages are built from many small fragments; building them with `format!` reads better than
// the allocation-free forms these lints suggest.
#![allow(clippy::format_collect, clippy::format_push_string)]

use std::collections::{BTreeMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use ignite_core::schedule::NextCopy;
use ignite_core::time::Timestamp;
use ignite_store::hub::{schedules, tickets};

use super::attention::{age, frame};
use super::common::{person, worker};
use super::components::{self as c, PageOptions, Tone, esc};
use super::data::ReadError;
use super::markdown::{self, Autolink};
use super::references::{display_id, mentions, ticket_url};

/// The page's path after the dashboard root.
pub(crate) const PATH: &str = "vizier";

/// The label that marks the vizier's meta-ticket.
const LABEL: &str = "vizier";

/// How many rounds the page reads: enough for a week of rounds every two hours.
const READ: i64 = 100;

/// How many rounds the history and the actions list show.
const SHOWN: usize = 30;

/// The section names of the vizier's page format, which the notes render as headings.
const NOTE_SECTIONS: [&str; 9] = [
    "Standing orders",
    "Check-backs",
    "Changes in flight",
    "Last rounds",
    "Closed for age",
    "Waiting",
    "Playbooks",
    "Proposal",
    "Outside my authority",
];

/// One copy of the meta-ticket.
struct Round {
    id: String,
    status: String,
    /// The session that claimed it, which is the actor of every change the round made.
    session: Option<String>,
    created_at: String,
    claimed_at: Option<String>,
    closed_at: Option<String>,
    close_reason: Option<String>,
    dollars: f64,
    model: Option<String>,
}

/// What one round did to one other ticket.
struct Action {
    round: String,
    ticket: String,
    title: String,
    /// What the round did, in order: "Filed", "Allocation 50 → 300", "Closed".
    verbs: Vec<String>,
    status: String,
    landed: bool,
    filed: bool,
}

/// The `vizier` page.
pub(crate) fn options(
    conn: &Connection,
    root: &str,
    project: &str,
    seq: &str,
    now: Timestamp,
) -> Result<PageOptions, ReadError> {
    let sub = "The role that balances the pool's work: its rounds, what they did and its page.";
    let meta_id: Option<String> = conn
        .query_row(
            "SELECT id FROM tickets WHERE type = 'meta'
               AND EXISTS (SELECT 1 FROM json_each(tickets.labels) WHERE value = ?1)
             ORDER BY status = 'open' DESC, created_at DESC LIMIT 1",
            params![LABEL],
            |row| row.get(0),
        )
        .optional()?;
    let Some(meta) = meta_id
        .map(|id| tickets::get(conn, &id, false, false, now))
        .transpose()?
        .flatten()
        .map(|detail| detail.ticket)
    else {
        let body = c::empty("No scheduled ticket is labelled vizier.");
        return Ok(frame(root, seq, PATH, sub, &body));
    };
    let meta_id = meta.id.as_str().to_owned();
    let rounds = rounds(conn, &meta_id)?;
    let actors: HashSet<&str> = rounds.iter().filter_map(|r| r.session.as_deref()).collect();
    let mut actions = Vec::new();
    for round in rounds.iter().take(SHOWN) {
        actions.extend(round_actions(conn, round, &meta_id, now)?);
    }
    let link_ids = |text: &str| -> String {
        mentions(
            project,
            text,
            &mut |name| match tickets::resolve(conn, name).ok().flatten() {
                Some(id) => c::link(
                    &ticket_url(root, id.as_str()),
                    &c::mono(&display_id(id.as_str())),
                    None,
                    "",
                ),
                None => esc(name),
            },
        )
    };

    let mut body = for_you(conn, root, &meta_id, &actors, &link_ids, now)?;
    let next = schedules::next_copy(conn, &meta, now)?;
    body += &c::section(
        "Status",
        &status(root, meta.every_hours, next, &rounds, now),
        None,
        Some("status"),
        3,
    );
    let history = if rounds.is_empty() {
        c::empty("No round has run yet.")
    } else {
        c::rows(rounds.iter().take(SHOWN).map(|r| round_row(root, r, now)))
    };
    body += &c::section(
        "Rounds",
        &history,
        Some(rounds.len().min(SHOWN)),
        Some("rounds"),
        3,
    );
    body += &c::section(
        "Actions",
        &actions_list(root, &actions),
        Some(actions.len()),
        Some("actions"),
        3,
    );
    let notes = if meta.notes.trim().is_empty() {
        c::empty("The vizier has not written its page yet.")
    } else {
        c::prose(&markdown::render(
            &note_headings(&meta.notes),
            &link_ids,
            &|text: &str| text.to_owned(),
        ))
    };
    let notes_head = format!(
        "{} · {}",
        c::link(
            &ticket_url(root, &meta_id),
            &c::mono(&display_id(&meta_id)),
            None,
            ""
        ),
        c::time(Some(&meta.updated_at.to_string()), "")
    );
    body += &c::section(
        "The vizier's page",
        &format!("<p class=\"c-muted\">{notes_head}</p>{notes}"),
        None,
        Some("page"),
        3,
    );
    Ok(frame(root, seq, PATH, sub, &body))
}

/// The newest [`READ`] copies of the meta-ticket `meta`, newest first, with what each spent.
fn rounds(conn: &Connection, meta: &str) -> Result<Vec<Round>, ReadError> {
    let mut statement = conn.prepare(
        "SELECT t.id, t.status, coalesce(t.session, t.assignee), t.created_at, t.claimed_at,
                t.closed_at, t.close_reason, s.model
         FROM tickets t LEFT JOIN transcript_sessions s ON s.session = coalesce(t.session, t.assignee)
         WHERE t.parent = ?1 ORDER BY t.created_at DESC, t.id DESC LIMIT ?2",
    )?;
    let mut found = statement
        .query_map(params![meta, READ], |row| {
            Ok(Round {
                id: row.get(0)?,
                status: row.get(1)?,
                session: row.get(2)?,
                created_at: row.get(3)?,
                claimed_at: row.get(4)?,
                closed_at: row.get(5)?,
                close_reason: row.get(6)?,
                dollars: 0.0,
                model: row.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut spend = conn.prepare("SELECT data FROM ticket_spend WHERE ticket = ?1")?;
    for round in &mut found {
        let windows = spend
            .query_map(params![round.id], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        for window in windows {
            let Ok(window) = serde_json::from_str::<Value>(&window) else {
                continue;
            };
            for segment in window["dollars"].as_array().into_iter().flatten() {
                round.dollars += segment["d"].as_f64().unwrap_or(0.0);
                if round.model.is_none() {
                    round.model = segment["m"].as_str().map(str::to_owned);
                }
            }
        }
    }
    Ok(found)
}

/// What `round` did to tickets other than itself and the meta-ticket, one entry per ticket in
/// the order the round first touched each.
fn round_actions(
    conn: &Connection,
    round: &Round,
    meta: &str,
    now: Timestamp,
) -> Result<Vec<Action>, ReadError> {
    let (Some(actor), Some(start)) = (&round.session, &round.claimed_at) else {
        return Ok(Vec::new());
    };
    let end = round.closed_at.clone().unwrap_or_else(|| now.to_string());
    let mut statement = conn.prepare(
        "SELECT h.ticket, h.change, t.title, t.status, t.landed_at IS NOT NULL, t.created_by = ?1
         FROM history h JOIN tickets t ON t.id = h.ticket
         WHERE h.actor = ?1 AND h.at >= ?2 AND h.at <= ?3 AND h.ticket NOT IN (?4, ?5)
         ORDER BY h.seq",
    )?;
    let rows = statement
        .query_map(params![actor, start, end, meta, round.id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, bool>(4)?,
                row.get::<_, bool>(5)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut order: Vec<String> = Vec::new();
    let mut by_ticket: BTreeMap<String, Action> = BTreeMap::new();
    for (ticket, change, title, status, landed, filed) in rows {
        let action = by_ticket.entry(ticket.clone()).or_insert_with(|| {
            order.push(ticket.clone());
            Action {
                round: round.id.clone(),
                ticket: ticket.clone(),
                title,
                verbs: if filed {
                    vec!["Filed".to_owned()]
                } else {
                    Vec::new()
                },
                status,
                landed,
                filed,
            }
        });
        for verb in verbs(&change, action.filed) {
            if !action.verbs.contains(&verb) {
                action.verbs.push(verb);
            }
        }
    }
    for action in by_ticket.values_mut() {
        if action.verbs.is_empty() {
            action.verbs.push("Edited".to_owned());
        }
    }
    Ok(order
        .iter()
        .filter_map(|ticket| by_ticket.remove(ticket))
        .collect())
}

/// What one changelog entry did, as the page names it. The creation of a ticket the round filed
/// is already "Filed", so its fields are not repeated.
fn verbs(change: &str, filed: bool) -> Vec<String> {
    let Ok(Value::Object(fields)) = serde_json::from_str::<Value>(change) else {
        return Vec::new();
    };
    let created = fields.get("title").is_some_and(|pair| pair[0].is_null());
    let mut found = Vec::new();
    if let Some(pair) = fields.get("allocation").filter(|_| !(created && filed)) {
        let shown = |value: &Value| {
            value
                .as_u64()
                .map_or("default".to_owned(), |n| n.to_string())
        };
        found.push(format!(
            "Allocation {} → {}",
            shown(&pair[0]),
            shown(&pair[1])
        ));
    }
    if let Some(pair) = fields.get("parent").filter(|_| !created) {
        found.push(match pair[1].as_str() {
            Some(parent) => format!("Moved under {}", display_id(parent)),
            None => "Moved out of its epic".to_owned(),
        });
    }
    match fields
        .get("status")
        .map(|pair| (pair[0].as_str(), pair[1].as_str()))
    {
        Some((_, Some("closed"))) => found.push("Closed".to_owned()),
        Some((Some("closed"), _)) => found.push("Reopened".to_owned()),
        _ => {}
    }
    found
}

/// The operator's latest comment on the meta-ticket with whether a round has answered it, and
/// the vizier's open proposals. Empty when there is neither.
fn for_you(
    conn: &Connection,
    root: &str,
    meta: &str,
    actors: &HashSet<&str>,
    link_ids: Autolink,
    now: Timestamp,
) -> Result<String, ReadError> {
    let comments = conn
        .prepare("SELECT author, at, text FROM comments WHERE ticket = ?1 ORDER BY n")?
        .query_map(params![meta], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let is_vizier = |author: &str| actors.contains(author) || author.starts_with("ignite-");
    let mut parts = Vec::new();
    if let Some(at) = comments
        .iter()
        .rposition(|(author, _, _)| !is_vizier(author))
    {
        let (author, when, text) = &comments[at];
        let reply = comments[at + 1..]
            .iter()
            .find(|(author, _, _)| is_vizier(author));
        let answer = match reply {
            Some((_, replied, _)) => c::dot(
                Tone::Green,
                &format!("Answered {} ago", age(now, Some(replied))),
                None,
            ),
            None => c::dot(
                Tone::Amber,
                "Not answered yet: the next round reads it",
                None,
            ),
        };
        let body = markdown::render(text, link_ids, &|text: &str| text.to_owned());
        parts.push(c::subsection(
            "Your latest order",
            &(c::comment(
                author,
                &person(Some(author)),
                &c::time(Some(when), ""),
                &body,
            ) + &format!("<p>{answer}</p>")),
            None,
            4,
        ));
    }
    let proposals = conn
        .prepare(
            "SELECT id, title, created_by, created_at FROM tickets
             WHERE status != 'closed'
               AND EXISTS (SELECT 1 FROM json_each(tickets.labels) WHERE value = 'proposal')
             ORDER BY created_at DESC",
        )?
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|(_, _, by, _)| actors.contains(by.as_str()))
        .map(|(id, title, _, at)| {
            c::row(
                &c::link(
                    &ticket_url(root, &id),
                    &esc(&format!("{} {title}", display_id(&id))),
                    None,
                    "",
                ),
                &format!("filed {}", c::time(Some(&at), "")),
                None,
            )
        })
        .collect::<Vec<_>>();
    if !proposals.is_empty() {
        parts.push(c::subsection("Open proposal", &c::rows(proposals), None, 4));
    }
    Ok(if parts.is_empty() {
        String::new()
    } else {
        c::section("For you", &parts.concat(), None, Some("for-you"), 3)
    })
}

/// The schedule and the rounds of the last day and week.
fn status(
    root: &str,
    every_hours: Option<u32>,
    next: Option<NextCopy>,
    rounds: &[Round],
    now: Timestamp,
) -> String {
    let live = rounds.iter().find(|r| r.status != "closed");
    let state = match live {
        Some(round) if round.claimed_at.is_some() => format!(
            "{} {} · {} for {}",
            c::dot(Tone::Green, "Running", None),
            c::link(
                &ticket_url(root, &round.id),
                &c::mono(&display_id(&round.id)),
                None,
                ""
            ),
            worker(round.session.as_deref(), &round.id),
            esc(&age(now, round.claimed_at.as_deref()))
        ),
        Some(round) => format!(
            "{} {} · filed {} ago",
            c::dot(Tone::Amber, "Waiting for a worker", None),
            c::link(
                &ticket_url(root, &round.id),
                &c::mono(&display_id(&round.id)),
                None,
                ""
            ),
            esc(&age(now, Some(&round.created_at)))
        ),
        None => c::dot(Tone::Muted, "Idle", None),
    };
    let next = match next {
        None => c::dot(Tone::Amber, "Paused", None),
        Some(NextCopy::Now) => "Due now".to_owned(),
        Some(NextCopy::At(at)) => c::time(Some(&at.to_string()), ""),
        Some(NextCopy::AfterLiveCopy) => "When the running round closes".to_owned(),
    };
    let last = rounds
        .iter()
        .find_map(|r| r.closed_at.as_deref())
        .map_or_else(|| "Never".to_owned(), |at| c::time(Some(at), ""));
    let within = |hours: f64| {
        let picked: Vec<&Round> = rounds
            .iter()
            .filter(|r| {
                Timestamp::parse(&r.created_at)
                    .is_ok_and(|at| now.seconds_since(at) <= hours * 3_600.0)
            })
            .collect();
        let dollars: f64 = picked.iter().map(|r| r.dollars).sum();
        format!("{} rounds · ${dollars:.2}", picked.len())
    };
    c::meta(&[
        ("Now".to_owned(), state),
        ("Last round closed".to_owned(), last),
        ("Next round".to_owned(), next),
        (
            "Every".to_owned(),
            every_hours.map_or_else(|| "No schedule".to_owned(), |n| format!("{n} hours")),
        ),
        ("Last 24 hours".to_owned(), within(24.0)),
        ("Last 7 days".to_owned(), within(168.0)),
    ])
}

/// One round in the history: its ID, state, model, cost and length, then its close note.
fn round_row(root: &str, round: &Round, now: Timestamp) -> String {
    let state = match (round.status.as_str(), &round.claimed_at) {
        ("closed", _) => c::dot(Tone::Muted, "Closed", None),
        (_, Some(_)) => c::dot(Tone::Green, "Running", None),
        _ => c::dot(Tone::Amber, "Waiting", None),
    };
    let length = match (&round.claimed_at, &round.closed_at) {
        (Some(start), Some(end)) => match (Timestamp::parse(start), Timestamp::parse(end)) {
            (Ok(start), Ok(end)) => {
                format!("{:.0} min", (end.seconds_since(start) / 60.0).max(0.0))
            }
            _ => String::new(),
        },
        (Some(start), None) => age(now, Some(start)),
        _ => String::new(),
    };
    let facts: Vec<String> = [
        round.model.clone().unwrap_or_default(),
        length,
        if round.dollars > 0.0 {
            format!("${:.2}", round.dollars)
        } else {
            String::new()
        },
    ]
    .into_iter()
    .filter(|fact| !fact.is_empty())
    .map(|fact| esc(&fact))
    .collect();
    let note = round
        .close_reason
        .as_deref()
        .map(|reason| format!("<br>{}", esc(reason)))
        .unwrap_or_default();
    let when = round.closed_at.as_deref().or(round.claimed_at.as_deref());
    c::row(
        &format!(
            // The row lays out each child of its main cell as a column, so the round's line
            // and its close note sit in one child, one above the other.
            "<span>{} {state}{}{note}</span>",
            c::link(
                &ticket_url(root, &round.id),
                &c::mono(&display_id(&round.id)),
                None,
                ""
            ),
            if facts.is_empty() {
                String::new()
            } else {
                c::muted(&format!(" · {}", facts.join(" · ")))
            }
        ),
        &c::time(when.or(Some(&round.created_at)), ""),
        None,
    )
}

/// The tickets the rounds touched, newest round first, with a count of what the filed ones
/// became.
fn actions_list(root: &str, actions: &[Action]) -> String {
    if actions.is_empty() {
        return c::empty("No round has filed, re-weighted or closed a ticket yet.");
    }
    let filed: Vec<&Action> = actions.iter().filter(|a| a.filed).collect();
    let landed = filed.iter().filter(|a| a.landed).count();
    let open = filed.iter().filter(|a| a.status != "closed").count();
    let summary = format!(
        "<p class=\"c-muted\">{} filed: {landed} landed, {open} open, {} closed without landing.</p>",
        filed.len(),
        filed.len() - landed - open
    );
    let rows = actions.iter().map(|action| {
        let (tone, label) = match (action.landed, action.status.as_str()) {
            (true, _) => (Tone::Green, "Landed"),
            (false, "closed") => (Tone::Muted, "Closed"),
            (false, "in_progress") => (Tone::Blue, "In progress"),
            (false, _) => (Tone::Neutral, "Open"),
        };
        c::row(
            &format!(
                "{} {}",
                c::link(
                    &ticket_url(root, &action.ticket),
                    &esc(&format!("{} {}", display_id(&action.ticket), action.title)),
                    None,
                    "",
                ),
                c::muted(&format!("· {}", esc(&action.verbs.join(", "))))
            ),
            &format!(
                "{} {}",
                c::chip(label, tone, None),
                c::link(
                    &ticket_url(root, &action.round),
                    &c::mono(&display_id(&action.round)),
                    None,
                    "c-muted",
                )
            ),
            None,
        )
    });
    summary + &c::rows(rows)
}

/// `notes` with each line that names a section of the vizier's page format made a heading, so
/// the list under it renders as a list.
fn note_headings(notes: &str) -> String {
    notes
        .lines()
        .map(|line| {
            if NOTE_SECTIONS.contains(&line.trim()) {
                format!("\n## {}\n", line.trim())
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
