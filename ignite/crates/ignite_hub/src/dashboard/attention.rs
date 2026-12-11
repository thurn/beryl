//! The shared fleet page frame and links, and the cards that say what needs a person.
// Pages are built from many small fragments; building them with `format!` reads better than
// the allocation-free forms these lints suggest.
#![allow(clippy::format_collect, clippy::format_push_string)]

use std::collections::HashMap;

use rusqlite::Connection;

use ignite_core::fleet::{FleetSettings, MachineState};
use ignite_core::time::Timestamp;
use ignite_store::hub::{fleet, fleet_settings, provider_usage, tickets, tip_coverage};

use super::common::{SITE_ICONS, brand};
use super::components::{self as c, Feed, PageOptions, Tone, esc};
use super::data::ReadError;
use super::references::{display_id, ticket_url};
use crate::upkeep::silent;

/// Workers whose command ran, or who stayed silent, longer than this are marked.
pub const STUCK_SECONDS: f64 = 600.0;

/// How long a machine may go without a heartbeat before it counts as gone.
pub const MACHINE_SILENT_SECONDS: f64 = 600.0;

/// The fleet pages, as `(path after the project home, label)`.
pub const PAGES: [(&str, &str); 11] = [
    ("available", "Available"),
    ("fleet", "Fleet"),
    ("efficiency", "Efficiency"),
    ("pool", "Pool"),
    ("epics", "Epics"),
    ("landings", "Landings"),
    ("tips", "Tips"),
    ("checks", "Checks"),
    ("finds", "Finds"),
    (super::reports::PATH, "Reports"),
    ("vizier", "Vizier"),
];

/// Links to the ticket home and every fleet page.
pub fn nav(root: &str) -> String {
    let mut links = vec![c::link(root, "Tickets", None, "")];
    links.extend(
        PAGES
            .iter()
            .map(|(path, label)| c::link(&format!("{root}{path}"), label, None, "")),
    );
    format!("<p class=\"c-muted\">{}</p>", links.join(" · "))
}

/// One fleet page: the title, the links to its siblings, then `body`.
pub fn frame(root: &str, seq: &str, path: &str, sub: &str, body: &str) -> PageOptions {
    let label = PAGES
        .iter()
        .find(|(candidate, _)| *candidate == path)
        .map_or(path, |(_, label)| *label);
    let name = brand();
    PageOptions {
        title: format!("{label} · {name}"),
        body: c::title(label, "", sub) + &nav(root) + body,
        feed: Some(Feed {
            seq: seq.to_owned(),
            tickets: None,
        }),
        root: root.to_owned(),
        asset_root: Some("/".to_owned()),
        icons: Some(SITE_ICONS),
        crumbs: vec![
            ("Tickets".to_owned(), Some(root.to_owned())),
            (label.to_owned(), None),
        ],
        brand: name,
        ..PageOptions::default()
    }
}

/// How long ago `iso` was, as "9 min", or "unknown".
pub fn age(now: Timestamp, iso: Option<&str>) -> String {
    let Some(then) = iso.and_then(|iso| Timestamp::parse(iso).ok()) else {
        return "unknown".to_owned();
    };
    let seconds = now.seconds_since(then).max(0.0);
    if seconds < 90.0 {
        format!("{} s", seconds.round())
    } else if seconds < 5400.0 {
        format!("{} min", (seconds / 60.0).round())
    } else if seconds < 129_600.0 {
        format!("{} h", (seconds / 3600.0).round())
    } else {
        format!("{} d", (seconds / 86_400.0).round())
    }
}

/// Seconds from `iso` to `now`, or `None` if `iso` is missing or unreadable.
pub fn seconds_since(now: Timestamp, iso: Option<&str>) -> Option<f64> {
    let then = Timestamp::parse(iso?).ok()?;
    Some(now.seconds_since(then))
}

/// Cards linking to tickets marked `needs:person`, with their notes. A ticket is left out
/// while a person could do nothing about it yet: when it waits on a live dependency (its own,
/// or one of an ancestor's), or when an ancestor epic is still `pending_approval`, which the
/// dashboard shows as parked. Recovered machine alerts also stay out while upkeep confirms
/// that the recovery holds.
fn person_cards(conn: &Connection, root: &str, now: Timestamp) -> Result<Vec<String>, ReadError> {
    let mut person = conn.prepare(
        "SELECT id, title, notes FROM tickets
         WHERE status != 'closed' AND EXISTS
           (SELECT 1 FROM json_each(tickets.labels) WHERE value = 'needs:person')
         ORDER BY id",
    )?;
    let waiting = person
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut parents = conn.prepare("SELECT id, parent, status FROM tickets")?;
    let parents: HashMap<String, (Option<String>, String)> = parents
        .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?
        .collect::<Result<_, _>>()?;
    let parked = |id: &str| {
        let mut next = parents.get(id).and_then(|(parent, _)| parent.as_deref());
        let mut steps = 0;
        while let Some(ancestor) = next {
            let Some((parent, status)) = parents.get(ancestor) else {
                return false;
            };
            if status == "pending_approval" {
                return true;
            }
            steps += 1;
            if steps > parents.len() {
                return false;
            }
            next = parent.as_deref();
        }
        false
    };
    let mut ready = Vec::new();
    for (id, title, notes) in waiting {
        if parked(&id) {
            continue;
        }
        let blocked = match tickets::load(conn, &id)? {
            Some(ticket) if silent::recovery_recorded(&ticket) => continue,
            Some(ticket) => tickets::readiness(conn, &[ticket], now)?
                .remove(0)
                .iter()
                .any(|blocker| blocker.rule == 2 || blocker.rule == 3),
            None => false,
        };
        if !blocked {
            ready.push((id, title, notes));
        }
    }
    Ok(ready
        .into_iter()
        .map(|(id, title, notes)| {
            let notes = notes.trim();
            let foot = if notes.is_empty() {
                String::new()
            } else {
                format!("<div class=\"c-card-foot\">{}</div>", esc(notes))
            };
            c::card(
                &ticket_url(root, &id),
                &format!(
                    "<div class=\"c-card-top\">{}{}</div><h3 class=\"c-card-title\">{}</h3>{foot}",
                    c::mono(&display_id(&id)),
                    c::dot(Tone::Red, "", None),
                    esc(&title)
                ),
                None,
            )
        })
        .collect())
}

pub(super) fn machine_state(
    conn: &Connection,
    name: &str,
    state: MachineState,
) -> Result<String, ReadError> {
    let actor = fleet_settings::state_actor(conn, name)?;
    Ok(actor.map_or_else(
        || state.to_string(),
        |actor| format!("{state} (set by {})", esc(&actor)),
    ))
}

/// Machines in a restricted state, or with a fault such as a missing heartbeat. A record that a
/// later registration under its name replaced never reports again, so it is left out.
fn machine_items(
    conn: &Connection,
    settings: &FleetSettings,
    now: Timestamp,
) -> Result<Vec<(Tone, String)>, ReadError> {
    let mut found = Vec::new();
    let mut machines = conn.prepare(
        "SELECT name, last_seen
         FROM machines WHERE replaced_by IS NULL ORDER BY name",
    )?;
    let machines = machines
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (name, last_seen) in machines {
        let state = settings.machine(&name).state;
        if state != MachineState::Active {
            let label = machine_state(conn, &name, state)?;
            found.push((Tone::Amber, format!("{} is {label}", esc(&name))));
        }
        let silent =
            seconds_since(now, Some(&last_seen)).is_none_or(|s| s > MACHINE_SILENT_SECONDS);
        if silent {
            found.push((
                Tone::Red,
                format!(
                    "{} has not reported for {}",
                    esc(&name),
                    age(now, Some(&last_seen))
                ),
            ));
        }
    }

    Ok(found)
}

/// The provider windows the hub is holding on every machine.
fn usage_items(conn: &Connection, now: Timestamp) -> Result<Vec<(Tone, String)>, ReadError> {
    use ignite_store::hub::fleet_settings;
    let settings = fleet_settings::settings(conn)?;
    let holds = provider_usage::held(conn, &settings, now)?;
    Ok(holds
        .into_iter()
        .flat_map(|(provider, holds)| {
            holds.into_iter().map(move |hold| {
                let text = format!("{provider} is on a usage hold ({})", hold.describe());
                (Tone::Amber, esc(&text))
            })
        })
        .collect())
}

/// Open regressions when no reporting machine can start a CLI worker: every machine is off,
/// silent or paused, or none of them has the CLI of a provider that takes unpinned work (see
/// [`provider_usage::taking_work`]).
fn regression_items(
    conn: &Connection,
    settings: &FleetSettings,
    root: &str,
    now: Timestamp,
) -> Result<Vec<(Tone, String)>, ReadError> {
    if !fleet::paused_everywhere(conn, now)? {
        let taking = provider_usage::taking_work(conn, settings, now)?;
        let mut candidates = conn.prepare(
            "SELECT name, last_seen, cli_apps FROM machines
             WHERE json_array_length(cli_apps) > 0 AND replaced_by IS NULL",
        )?;
        let candidates = candidates
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        if candidates.iter().any(|(name, last_seen, apps)| {
            let apps: Vec<String> = serde_json::from_str(apps).unwrap_or_default();
            settings.machine(name).state != MachineState::Off
                && seconds_since(now, Some(last_seen))
                    .is_some_and(|age| age <= MACHINE_SILENT_SECONDS)
                && apps.iter().any(|app| taking.contains(app))
        }) {
            return Ok(Vec::new());
        }
    }
    let mut found = Vec::new();
    let mut regressions = conn.prepare(
        "SELECT r.check_name, r.ticket FROM regressions r JOIN tickets t ON t.id = r.ticket
         WHERE r.state IN ('open', 'reopened') AND t.status != 'in_progress'
         ORDER BY r.check_name",
    )?;
    let regressions = regressions
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (check, ticket) in regressions {
        found.push((
            Tone::Red,
            format!(
                "The regression in {} ({}) has no worker that can take it",
                esc(&check),
                c::link(
                    &ticket_url(root, &ticket),
                    &esc(&display_id(&ticket)),
                    None,
                    ""
                )
            ),
        ));
    }

    Ok(found)
}

/// Tickets holding `master` back, shown when a machine's fleet state limits its work,
/// hand-offs are paused across the fleet, or no provider takes unpinned work.
fn held_items(
    conn: &Connection,
    settings: &FleetSettings,
    root: &str,
    now: Timestamp,
) -> Result<Vec<(Tone, String)>, ReadError> {
    let pause = fleet::fleet_pause(conn, now)?;
    let everywhere = pause == fleet::FleetPause::Everything;
    let no_provider = provider_usage::taking_work(conn, settings, now)?.is_empty();
    let limited = settings
        .machines
        .values()
        .any(|setting| setting.state != MachineState::Active)
        || pause == fleet::FleetPause::ExceptHoldingMaster;
    if !everywhere && !no_provider && !limited {
        return Ok(Vec::new());
    }
    let mut holding = conn.prepare(
        "SELECT id FROM tickets t WHERE status != 'closed'
           AND (id IN (SELECT ticket FROM regressions WHERE state IN ('open', ?1))
                OR EXISTS (SELECT 1 FROM json_each(t.labels) WHERE value = 'justiciar'))
         ORDER BY id",
    )?;
    let holding = holding
        .query_map([ignite_store::hub::tips::REOPENED], |row| {
            row.get::<_, String>(0)
        })?
        .collect::<Result<Vec<_>, _>>()?;
    if holding.is_empty() {
        return Ok(Vec::new());
    }
    let links: Vec<String> = holding
        .iter()
        .map(|id| c::link(&ticket_url(root, id), &esc(&display_id(id)), None, ""))
        .collect();
    let (tone, text) = if everywhere {
        (
            Tone::Red,
            "Hand-offs are paused on every machine, so nobody takes the tickets holding \
             master back"
                .to_owned(),
        )
    } else if no_provider {
        (
            Tone::Red,
            "No provider takes new work (each is off, at share 0 or past its usage limit), so \
             nobody takes the tickets holding master back"
                .to_owned(),
        )
    } else {
        (Tone::Amber, "Tickets holding master back".to_owned())
    };
    Ok(vec![(tone, format!("{text}: {}", links.join(", ")))])
}

/// Live tickets pinned to an unknown machine or provider.
fn stranded_items(conn: &Connection, root: &str) -> Result<Vec<(Tone, String)>, ReadError> {
    let link = |id: &str| c::link(&ticket_url(root, id), &esc(&display_id(id)), None, "");
    Ok(crate::upkeep::machines::unassignable(conn)?
        .into_iter()
        .map(|(id, reason)| {
            (
                Tone::Orange,
                format!("No machine can run {}: {}", link(&id), esc(&reason)),
            )
        })
        .collect())
}

/// Tickets held for over a day by a session that is still active. Upkeep neither files a ticket
/// for these nor releases them, since a slow landing gate can run for hours, so this card is
/// where a person sees a session that may be looping.
fn long_held_items(
    conn: &Connection,
    root: &str,
    now: Timestamp,
) -> Result<Vec<(Tone, String)>, ReadError> {
    Ok(crate::upkeep::stuck::active_held(conn, now)?
        .into_iter()
        .map(|(id, hours)| {
            let link = c::link(&ticket_url(root, &id), &esc(&display_id(&id)), None, "");
            (
                Tone::Amber,
                format!("Ticket {link} in progress for {hours} hours, session active"),
            )
        })
        .collect())
}

/// Tip coverage gaps that only wait for tip rounds, shown as status on the home page.
pub(super) fn owed_lines(conn: &Connection, now: Timestamp) -> Result<Vec<String>, ReadError> {
    Ok(tip_coverage::get(conn, now)?
        .owed_warnings(now)
        .map(|line| esc(&line))
        .collect())
}

/// Active, reporting machines that can take more tickets while no eligible ticket is available
/// for them.
fn idle_machine_items(
    conn: &Connection,
    root: &str,
    now: Timestamp,
) -> Result<Vec<(Tone, String)>, ReadError> {
    let idle = crate::routes::dispatch::view::idle_machines(conn, now, MACHINE_SILENT_SECONDS)?;
    if idle.is_empty() {
        return Ok(Vec::new());
    }
    let link = c::link(&format!("{root}available"), "Available", None, "");
    let names = format_machine_list(&idle);
    let text = if idle.len() == 1 {
        format!(
            "{names} is idle: it can take more tickets, but no eligible tickets are available \
             ({link})"
        )
    } else {
        format!(
            "{names} are idle: they can take more tickets, but no eligible tickets are available \
             ({link})"
        )
    };
    Ok(vec![(Tone::Amber, text)])
}

fn format_machine_list(names: &[String]) -> String {
    let escaped: Vec<String> = names.iter().map(|name| esc(name)).collect();
    match escaped.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} and {second}"),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

/// Warnings that need a person, each with the tone it is shown in.
fn warning_items(
    conn: &Connection,
    root: &str,
    now: Timestamp,
) -> Result<Vec<(Tone, String)>, ReadError> {
    let settings = fleet_settings::settings(conn)?;
    let mut found: Vec<_> = tip_coverage::get(conn, now)?
        .machine_warnings(now)
        .map(|line| (Tone::Amber, esc(&line)))
        .collect();
    found.extend(machine_items(conn, &settings, now)?);
    found.extend(usage_items(conn, now)?);
    found.extend(regression_items(conn, &settings, root, now)?);
    found.extend(held_items(conn, &settings, root, now)?);
    found.extend(stranded_items(conn, root)?);
    found.extend(long_held_items(conn, root, now)?);
    found.extend(idle_machine_items(conn, root, now)?);
    Ok(found)
}

/// The ticket and warning cards for the home page's attention section.
pub(super) fn cards(
    conn: &Connection,
    root: &str,
    now: Timestamp,
) -> Result<Vec<String>, ReadError> {
    let mut cards = person_cards(conn, root, now)?;
    cards.extend(warning_items(conn, root, now)?.into_iter().map(|(tone, text)| {
        format!(
            "<div class=\"c-card c-card-static\"><div class=\"c-card-top\">{}</div><div>{text}</div></div>",
            c::dot(tone, "", None)
        )
    }));
    Ok(cards)
}
