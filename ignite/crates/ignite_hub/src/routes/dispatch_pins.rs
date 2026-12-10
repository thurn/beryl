//! Pin and model label resolution for dispatch, including the fallback for work holding master
//! back and for finished work pinned to a machine that cannot land it.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;

use ignite_core::config::Os;
use ignite_core::dispatch::{RequiredFamily, SavedWork};
use ignite_core::fleet::MachineState;
use ignite_core::ids::{SessionId, TicketId};
use ignite_core::machine_speed::LANDING_FASTER_BY;
use ignite_core::pins::Pins;
use ignite_core::protocol::tickets::{REVERTED_KEY, Ticket};
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::{fleet, fleet_settings, machine_speeds, pins, tickets};

use crate::routes::dispatch::CLOUD_MACHINE;

/// A blocker pinned to a machine can run elsewhere after half an hour of silence.
const FALLBACK_SECONDS: f64 = 30.0 * 60.0;

/// Give the original worker ten minutes to resume the transcript. The machine may still be
/// reporting when no suitable worker can start, for example when the provider is on a usage hold.
const BUSY_FALLBACK_SECONDS: f64 = 10.0 * 60.0;

/// Resolve inherited pins and the temporary routing to a culprit's transcript.
pub(super) fn effective(
    conn: &Connection,
    ticket: &Ticket,
    heard: &HashSet<String>,
    now: Timestamp,
) -> Result<Pins> {
    if let Some(affinity) = crate::upkeep::culprit_affinity::affinity(ticket)
        && ticket.labels.contains(&affinity.machine_label)
        && let Some(machine) = affinity.machine_label.strip_prefix("machine:")
    {
        let reverted = ticket.metadata.contains_key(REVERTED_KEY);
        let temporary_label =
            (reverted && affinity.added_label).then_some(affinity.machine_label.as_str());
        let mut pins = pins::of_excluding(conn, ticket.id.as_str(), temporary_label)?;
        let live = heard.contains(&machine.to_ascii_lowercase())
            && (!(ticket.fallback || reverted)
                || now.seconds_since(ready_since(conn, ticket)?) < BUSY_FALLBACK_SECONDS);
        if reverted {
            if live
                && pins.admits_machine(machine)
                && pins.admits_provider(&affinity.landing.provider)
            {
                pins.machine = Some(machine.to_owned());
                pins.provider = Some(affinity.landing.provider);
            }
            return Ok(pins);
        }
        if live {
            pins.machine = Some(machine.to_owned());
            pins.provider = Some(affinity.landing.provider);
        } else {
            // The machine is silent, or busy past `BUSY_FALLBACK_SECONDS` while `master` waits.
            // The transcript stays on the original machine. Any fallback worker starts fresh.
            pins.machine = None;
        }
        return Ok(pins);
    }
    let mut pins = pins::of(conn, ticket.id.as_str())?;
    if ticket.fallback
        && pins.machine.as_ref().is_some_and(|name| {
            !name.eq_ignore_ascii_case(CLOUD_MACHINE) && !heard.contains(&name.to_ascii_lowercase())
        })
    {
        pins.machine = None;
    }
    // The session that last held the ticket continues it, as a culprit's worker does, while its
    // machine reports and for ten minutes after the ticket became ready again.
    if let Some(holder) = crate::upkeep::last_holder::of(ticket)
        && heard.contains(&holder.name)
        && pins.admits_machine(&holder.name)
        && pins.admits_provider(&holder.provider)
        && now.seconds_since(ready_since(conn, ticket)?) < BUSY_FALLBACK_SECONDS
    {
        pins.machine = Some(holder.name);
        pins.provider = Some(holder.provider);
    }
    Ok(pins)
}

/// The session to name in a reservation of each ready ticket that `machine` (its name) may
/// continue, by ticket, with the session's provider: the ticket's last holder, while
/// [`effective`] pins the ticket to that holder's machine and provider. A reverted ticket or a
/// regression that has a culprit's transcript to resume is left to the culprit hand-off, and a
/// session that holds a ticket or a reservation now cannot take another.
pub(super) fn continuations(
    conn: &Connection,
    ready: &[ignite_core::dispatch::ReadyTicket],
    machine: &str,
) -> Result<HashMap<TicketId, (SessionId, String)>> {
    let mut found = HashMap::new();
    for candidate in ready {
        if !candidate
            .pins
            .machine
            .as_deref()
            .is_some_and(|pin| pin.eq_ignore_ascii_case(machine))
        {
            continue;
        }
        let Some(ticket) = tickets::load(conn, candidate.id.as_str())? else {
            continue;
        };
        let Some(holder) = crate::upkeep::last_holder::of(&ticket) else {
            continue;
        };
        let pinned = candidate.pins.provider.as_deref() == Some(holder.provider.as_str())
            && holder.name.eq_ignore_ascii_case(machine);
        if !pinned || crate::upkeep::culprit_affinity::affinity(&ticket).is_some() {
            continue;
        }
        let busy: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM tickets WHERE assignee = ?1 AND status = 'in_progress')
                 OR EXISTS (SELECT 1 FROM reservations WHERE session = ?1)",
            [holder.session.as_str()],
            |row| row.get(0),
        )?;
        if !busy {
            found.insert(candidate.id.clone(), (holder.session, holder.provider));
        }
    }
    Ok(found)
}

/// Seen on 2026-12-02: a ladder measurement and its commit were finished by 2026-12-01 12:53Z on
/// cygnus, the machine its `machine:cygnus` label pins it to. Its landing gates there (speed
/// 0.09 of jarvis) stalled twice. The operator set cygnus to `checks-only` at 22:04Z and it
/// stopped reporting at 00:46Z, yet the ticket waited, ready and unclaimed, for more than 13
/// hours while jarvis and multivac had idle workers, because the pin bound it to cygnus alone.
/// A physical machine pin says where a ticket's work has to run. Landing finished work needs only
/// the saved branch, the operating system the ticket requires (`needs_os`) and the check families
/// its files need, which dispatch matches separately. So when `saved` is
/// [`SavedWork::Finished`], a pin to a physical machine outside `landers` is dropped and any
/// machine that fits the rest may land the branch. `machine:cloud` is kept: `"cloud"` is not a
/// registered physical machine, so `landers` never contains it, and a cloud pin binds the ticket
/// (including its landing attribution) to cloud sessions.
pub(super) fn free_finished_landing(pins: &mut Pins, saved: SavedWork, landers: &HashSet<String>) {
    if saved == SavedWork::Finished
        && pins.machine.as_ref().is_some_and(|name| {
            !name.eq_ignore_ascii_case(CLOUD_MACHINE)
                && !landers.contains(&name.to_ascii_lowercase())
        })
    {
        pins.machine = None;
    }
}

/// The names, in lower case, of the machines that can land finished work pinned to them: heard
/// from in the last [`FALLBACK_SECONDS`], `active` rather than `checks-only` or `off`, and no
/// more than [`LANDING_FASTER_BY`] times slower than the fastest such machine, the same ratio at
/// which `POST /landing/move` moves a running landing.
pub(super) fn landers(conn: &Connection, heard: &HashSet<String>) -> Result<HashSet<String>> {
    let settings = fleet_settings::settings(conn)?;
    let speeds = machine_speeds::speeds(conn, &settings)?;
    let able: Vec<(String, f64)> = fleet::machines(conn)?
        .into_iter()
        .filter(|machine| {
            heard.contains(&machine.name.to_ascii_lowercase())
                && settings.machine(&machine.name).state == MachineState::Active
        })
        .map(|machine| {
            let speed = machine_speeds::of(&speeds, &machine.name).value();
            (machine.name.to_ascii_lowercase(), speed)
        })
        .collect();
    let fastest = able.iter().map(|(_, speed)| *speed).fold(0.0, f64::max);
    Ok(able
        .into_iter()
        .filter(|(_, speed)| speed * LANDING_FASTER_BY >= fastest)
        .map(|(name, _)| name)
        .collect())
}

/// Adds the `tier:` and `effort:` labels `ticket` inherits from its nearest ancestor with one,
/// for each kind it has no label of its own. Every check of a ready ticket's tier (which worker
/// runs its model, which provider's table has it) then reads the tier the worker will use.
pub(super) fn add_inherited_model_labels(conn: &Connection, ticket: &mut Ticket) -> Result<()> {
    pins::model_labels(conn, ticket.id.as_str())?.add_missing_to(&mut ticket.labels);
    Ok(())
}

/// When the ticket last became ready for a new worker, or when it was created: the last time it
/// was released, became open, lost its assignee or was reverted.
///
/// Seen on 2026-12-09: a justiciar ticket's landing was reverted at 22:58:43Z, which pinned it to
/// cygnus, the machine holding the transcript. Jarvis claimed it two minutes later and started a
/// fresh session, and cygnus resumed the transcript for the same work six minutes after that.
/// The revert took the ticket from a worker, setting it open and unassigned, but left its claim
/// time in place. Only a cleared claim time and the reopening of a closed ticket counted here
/// then, so the ten minutes were measured from a release at 20:56Z and had long run out.
fn ready_since(conn: &Connection, ticket: &Ticket) -> Result<Timestamp> {
    let released: Option<String> = conn.query_row(
        &format!(
            "SELECT max(at) FROM history WHERE ticket = ?1 \
             AND (json_type(change, '$.claimed_at[1]') = 'null' \
                  OR json_extract(change, '$.status[1]') = 'open' \
                  OR json_type(change, '$.assignee[1]') = 'null' \
                  OR json_type(change, '$.metadata[1].{REVERTED_KEY}') = 'object')"
        ),
        [ticket.id.as_str()],
        |row| row.get(0),
    )?;
    Ok(released
        .and_then(|at| at.parse::<Timestamp>().ok())
        .map_or(ticket.created_at, |at| at.max(ticket.created_at)))
}

/// Each registered machine's operating system and the check families it last reported, by its
/// name in lower case. An empty family list means every family its system supports.
pub(super) fn machine_capabilities(
    conn: &Connection,
) -> Result<HashMap<String, (Os, Vec<String>)>> {
    Ok(fleet::machines(conn)?
        .into_iter()
        .filter_map(|machine| {
            let os = [Os::Macos, Os::Windows, Os::Linux]
                .into_iter()
                .find(|os| os.as_str() == machine.os)?;
            let families = serde_json::from_str(&machine.families).unwrap_or_default();
            Some((machine.name.to_ascii_lowercase(), (os, families)))
        })
        .collect())
}

/// Seen on 2026-12-04: TZ4VD, which adds multivac's calibration to the count gate, waited ready
/// for 196 hours while multivac handed off other tickets every hour. It is pinned to multivac
/// and names `count-gate.toml`, an input of the `counts` family, which only a machine with a
/// calibration runs and reports. So the ticket required a family its only machine would report
/// once the ticket landed. A ticket pinned to a machine can run nowhere else, so, like the
/// families its system never runs, a family the machine does not report (`runs`, empty for
/// every family) is left to tip verification rather than required. A regression ticket keeps
/// its families, because its fix has to pass the checks that failed.
pub(super) fn limit_to_pinned_machine(families: &mut Vec<RequiredFamily>, runs: &[String]) {
    if !runs.is_empty() {
        families.retain(|family| runs.contains(&family.name));
    }
}

/// The names, in lower case, of the machines the hub heard from in the last
/// [`FALLBACK_SECONDS`].
pub(super) fn heard_machines(conn: &Connection, now: Timestamp) -> Result<HashSet<String>> {
    Ok(fleet::machines(conn)?
        .into_iter()
        .filter(|machine| {
            machine
                .last_seen
                .parse::<Timestamp>()
                .is_ok_and(|seen| now.seconds_since(seen) < FALLBACK_SECONDS)
        })
        .map(|machine| machine.name.to_ascii_lowercase())
        .collect())
}

pub(super) fn allows_continuation(
    conn: &Connection,
    ticket: &ignite_core::dispatch::ReadyTicket,
    machine: &ignite_core::ids::MachineId,
    name: &str,
    app: &str,
) -> Result<bool> {
    if !ticket.pins.admits_machine(name) || !ticket.pins.admits_provider(app) {
        return Ok(false);
    }
    if !ticket.needs.is_empty() {
        let offers = super::super::families::routing::Routing::load(conn)?.offers(name);
        if ticket.unmet_need(offers.as_deref()).is_some() {
            return Ok(false);
        }
    }
    if ticket.needs_os.is_none() && ticket.families.is_empty() {
        return Ok(true);
    }
    Ok(fleet::dispatch_capabilities(conn, machine.as_str())?
        .is_some_and(|(_, os, families)| ticket.platform_fits(os, &families)))
}
