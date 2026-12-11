//! A ticket for a person when a machine that should be working stops reporting.
//!
//! On 2026-11-25 the drive holding a Windows machine's trees stopped answering. Its daemon hung,
//! its heartbeats stopped, and nothing in the fleet said so: people noticed only because
//! `master` stopped moving, and a person had to turn the machine off and reboot it. The existing
//! machine ticket in `stuck.rs` is filed only after a tip has waited an hour, and tip
//! verification now defers a platform whose machines have all gone silent
//! ([`fleet_settings::unavailable_platforms`]), so a tip may never wait that long.
//!
//! [`machines_silent`] files a P0 ticket labelled `needs:person`, which the dashboard shows as an
//! attention card, for each machine that is not set off and has sent no heartbeat for
//! [`fleet_settings::ONLINE_SECONDS`]. The ticket closes by itself once the machine has reported
//! again or been set off ([`verdict`], called from `clearing_kinds.rs`). It has a signature of
//! its own rather than sharing the one in `stuck.rs`: a new sighting moves a ticket's clearing
//! time, and silence is not what that ticket waits on.
//!
//! A machine's monitor can file the same ticket sooner: when a drive holding its trees stops
//! answering, it posts `POST /machines/storage-stuck` ([`storage_stuck`]), and the ticket names
//! the drive as the cause at once instead of after half an hour of silence.

use std::collections::BTreeMap;

use rusqlite::Connection;

use ignite_core::fleet::{FleetSettings, MachineState};
use ignite_core::pins::machine_label;
use ignite_core::protocol::machine_state::StorageStuck;
use ignite_core::protocol::tickets::{Ticket, TicketFields, TicketType};
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::{fleet, fleet_settings, rows};

use super::clearing_kinds::{Fault, Verdict};
use super::filing::{self, Author, CLEARED_SINCE_KEY, Filed, Filing, UPKEEP};
use super::parse_time;
use super::signature::Signature;

/// The signature category of these tickets, whose subject is the machine's ID.
pub const CATEGORY: &str = "silent";

const RECOVERY_NOTE: &str = "Ignite closes this ticket automatically once it confirms recovery. \
    It waits longer if the fault returned after an automatic close.";

/// Whether upkeep has seen this machine fault clear. A new sighting unsets the recovery marker.
pub(crate) fn recovery_recorded(ticket: &Ticket) -> bool {
    ticket.metadata.contains_key(CLEARED_SINCE_KEY)
        && Fault::of(&ticket.metadata).is_some_and(|fault| fault.category == CATEGORY)
}

/// A machine silent for longer than this is taken to be retired, not failing, and files nothing.
pub const RETIRED_SECONDS: f64 = 24.0 * 3_600.0;

/// Files one ticket for each machine that is not off and has been silent for between
/// [`fleet_settings::ONLINE_SECONDS`] and [`RETIRED_SECONDS`].
pub fn machines_silent(conn: &mut Connection, now: Timestamp) -> Result<Vec<Filed>> {
    let settings = fleet_settings::settings(conn)?;
    let mut filed = Vec::new();
    // A machine registered again under a new ID replaces its old record, so the old record is
    // not listed and files nothing.
    for machine in fleet::machines(conn)? {
        if settings.machine(&machine.name).state == MachineState::Off {
            continue;
        }
        let silent_s = now.seconds_since(parse_time(&machine.last_seen)?);
        if !(fleet_settings::ONLINE_SECONDS..RETIRED_SECONDS).contains(&silent_s) {
            continue;
        }
        let body = format!(
            "Machine {name} ({id}) has sent no heartbeat since {last_seen}, {minutes:.0} minutes \
             ago, and it is not set off. Its daemon is hung or stopped, or the machine itself is \
             down. Until it reports again, tip verification defers checks that only its \
             platform can run if no other machine of that platform is reporting, and after two \
             hours the hub gives its claimed tickets back to the queue.\n\n\
             What to do: reach the machine (over SSH, or in person) and run `ignite doctor`. If \
             the machine does not answer, or a drive holding its trees does not answer, reboot \
             it. Set it `off` (`ignite fleet machine {name} --state off`) if it will stay down. \
             {RECOVERY_NOTE}",
            name = machine.name,
            id = machine.id,
            last_seen = machine.last_seen,
            minutes = silent_s / 60.0,
        );
        let filing = Filing {
            signature: Signature::of_subject(&machine.id, CATEGORY),
            evidence: machine.last_seen.clone(),
            fields: TicketFields {
                title: Some(format!("Machine {} has stopped reporting", machine.name)),
                body: Some(body),
                ticket_type: Some(TicketType::Bug),
                priority: Some(0),
                labels: Some(vec![
                    "fleet".to_owned(),
                    "needs:person".to_owned(),
                    machine_label(&machine.name),
                ]),
                ..TicketFields::default()
            },
            deps: Vec::new(),
            released: true,
            person: false,
        };
        filed.push(filing::file(conn, UPKEEP, &filing, now)?);
    }
    Ok(filed)
}

/// Files the machine's ticket for a person, or adds to it, because its monitor reported that
/// the drive at `report.root` has not answered since `report.since`. `author.machine` is the
/// reporting machine's ID, so the ticket is the one [`machines_silent`] would file for it.
pub fn storage_stuck(
    conn: &mut Connection,
    author: Author,
    report: &StorageStuck,
    now: Timestamp,
) -> Result<Filed> {
    let host = &report.host;
    let body = format!(
        "The monitor on machine {host} ({id}) found that the drive holding its trees at {root} \
         has not answered a metadata read since {since}. Processes that touch it block in the \
         kernel and cannot be ended, so the monitor has stopped kickstarting the daemon: a new \
         daemon would block too. The machine's heartbeats are likely to stop.\n\n\
         What to do: restart the machine, and power-cycle it if an ordinary restart hangs. Then \
         look in its system log for resets of the disk or virtual disk that holds {root}. The \
         monitor restarts the machine itself only when its `[machine.{host}]` entry in \
         `ignite.toml` sets `stuck_storage_reboot_after_s`. {RECOVERY_NOTE}",
        id = author.machine,
        root = report.root,
        since = report.since,
    );
    let filing = Filing {
        signature: Signature::of_subject(author.machine, CATEGORY),
        evidence: format!("storage-stuck {}", report.since),
        fields: TicketFields {
            title: Some(format!(
                "Machine {host} has a trees drive that stopped answering"
            )),
            body: Some(body),
            ticket_type: Some(TicketType::Bug),
            priority: Some(0),
            labels: Some(vec![
                "fleet".to_owned(),
                "needs:person".to_owned(),
                machine_label(host),
            ]),
            ..TicketFields::default()
        },
        deps: Vec::new(),
        released: true,
        person: false,
    };
    fleet_settings::record_storage_stuck(conn, author.machine, now)?;
    filing::file(conn, author, &filing, now)
}

/// Whether the machine `id` is still silent since the ticket last saw it at `sighted`.
/// `replaced` maps each replaced machine's ID to its replacement's: a reinstalled machine never
/// reports under its old ID again, so its ticket would otherwise stay open for good, as cygnus's
/// did on 2026-12-03.
pub fn verdict(
    machines: &[rows::Machine],
    replaced: &BTreeMap<String, String>,
    settings: &FleetSettings,
    id: &str,
    sighted: Timestamp,
) -> Verdict {
    if let Some(new) = replaced.get(id) {
        return Verdict::Cleared(format!(
            "machine {id} registered again as {new}, which replaces it."
        ));
    }
    let Some(machine) = machines.iter().find(|machine| machine.id == id) else {
        return Verdict::Cleared(format!("machine {id} is no longer registered."));
    };
    if settings.machine(&machine.name).state == MachineState::Off {
        return Verdict::Cleared(format!("machine {} was set off.", machine.name));
    }
    match parse_time(&machine.last_seen) {
        Ok(seen) if seen > sighted => Verdict::Cleared(format!(
            "machine {} reported at {}.",
            machine.name, machine.last_seen
        )),
        _ => Verdict::Present,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upkeep::filing::Change;
    use ignite_core::config::Os;
    use ignite_core::ids::MachineId;
    use ignite_core::protocol::hub::MachineRegister;
    use ignite_core::protocol::tickets::Status;
    use ignite_store::hub::{self, tickets};

    fn at(seconds: f64) -> Timestamp {
        Timestamp::parse("2026-11-25T05:58:00Z")
            .unwrap()
            .plus_seconds(seconds)
    }

    fn register(conn: &Connection, id: &str, name: &str, now: Timestamp) {
        let register = MachineRegister {
            machine: MachineId::new(id).unwrap(),
            name: name.to_owned(),
            os: Os::Windows,
            cores: 12,
            memory_mb: 32_768,
            families: Vec::new(),
            version: "v".to_owned(),
        };
        fleet::register(conn, &register, now).unwrap();
    }

    #[test]
    fn a_machine_silent_for_half_an_hour_gets_one_ticket_for_a_person() {
        let mut conn = hub::open_in_memory().unwrap();
        register(&conn, "m-w", "cygnus", at(0.0));
        register(&conn, "m-1", "jarvis", at(0.0));

        assert!(
            machines_silent(&mut conn, at(fleet_settings::ONLINE_SECONDS - 1.0))
                .unwrap()
                .is_empty()
        );

        // jarvis keeps reporting; cygnus does not.
        register(&conn, "m-1", "jarvis", at(1_700.0));
        let filed = machines_silent(&mut conn, at(fleet_settings::ONLINE_SECONDS)).unwrap();
        assert_eq!(filed.len(), 1);
        assert_eq!(filed[0].change, Change::Created);
        let ticket = tickets::load(&conn, &filed[0].ticket).unwrap().unwrap();
        assert_eq!(ticket.title, "Machine cygnus has stopped reporting");
        assert_eq!(ticket.priority, 0);
        assert_eq!(ticket.status, Status::Open);
        for label in ["fleet", "needs:person", "machine:cygnus"] {
            assert!(ticket.labels.iter().any(|l| l == label), "{label}");
        }

        // Later passes add nothing while the machine stays silent.
        let again = machines_silent(&mut conn, at(3_000.0)).unwrap();
        assert!(again.iter().all(|f| f.change == Change::Unchanged));
    }

    #[test]
    fn the_ticket_closes_once_the_machine_has_reported_again_for_an_hour() {
        let mut conn = hub::open_in_memory().unwrap();
        let mut upkeep = crate::upkeep::Upkeep::new(None).unwrap();
        register(&conn, "m-w", "cygnus", at(0.0));
        let report = upkeep
            .pass(&mut conn, at(fleet_settings::ONLINE_SECONDS))
            .unwrap();
        assert_eq!(report.tickets_filed.len(), 1);
        let id = report.tickets_filed[0].clone();

        let mut closed = Vec::new();
        for step in 1..=10 {
            let now = at(fleet_settings::ONLINE_SECONDS + 600.0 * f64::from(step));
            register(&conn, "m-w", "cygnus", now);
            closed.extend(upkeep.pass(&mut conn, now).unwrap().tickets_closed);
        }
        assert_eq!(closed, vec![id.clone()]);
        let reason = tickets::load(&conn, &id)
            .unwrap()
            .unwrap()
            .close_reason
            .unwrap();
        assert!(reason.contains("cygnus reported"), "{reason}");
    }

    #[test]
    fn a_machine_set_off_or_long_retired_files_nothing() {
        let mut conn = hub::open_in_memory().unwrap();
        register(&conn, "m-w", "cygnus", at(0.0));
        register(&conn, "m-old", "hal", at(0.0));
        hub::fleet_settings::set_machine_state(
            &mut conn,
            "m-w",
            MachineState::Off,
            "operator",
            at(0.0),
        )
        .unwrap();
        // hal was last heard from more than a day ago.
        assert!(
            machines_silent(&mut conn, at(RETIRED_SECONDS))
                .unwrap()
                .is_empty()
        );
        // cygnus is off, so its silence is expected.
        assert!(
            machines_silent(&mut conn, at(fleet_settings::ONLINE_SECONDS))
                .unwrap()
                .iter()
                .all(|f| tickets::load(&conn, &f.ticket)
                    .unwrap()
                    .unwrap()
                    .title
                    .contains("hal"))
        );
    }

    #[test]
    fn a_stuck_drive_report_files_the_ticket_at_once_and_silence_adds_to_it() {
        let mut conn = hub::open_in_memory().unwrap();
        register(&conn, "m-w", "cygnus", at(0.0));
        let report = StorageStuck {
            host: "cygnus".to_owned(),
            root: "E:\\trees".to_owned(),
            since: at(60.0),
        };
        let author = Author {
            actor: "ignite-monitor",
            machine: "m-w",
        };
        let filed = storage_stuck(&mut conn, author, &report, at(120.0)).unwrap();
        assert_eq!(filed.change, Change::Created);
        assert!(
            fleet_settings::unavailable_platforms(
                &conn,
                &fleet_settings::settings(&conn).unwrap(),
                at(120.0),
            )
            .unwrap()
            .contains(&Os::Windows)
        );
        let ticket = tickets::load(&conn, &filed.ticket).unwrap().unwrap();
        assert_eq!(ticket.priority, 0);
        assert!(ticket.title.contains("trees drive"), "{}", ticket.title);
        assert!(ticket.body.contains("E:\\trees"), "{}", ticket.body);
        for label in ["needs:person", "machine:cygnus"] {
            assert!(ticket.labels.iter().any(|l| l == label), "{label}");
        }
        // The same report again adds nothing; the machine's silence later adds to the same
        // ticket rather than filing a second.
        let again = storage_stuck(&mut conn, author, &report, at(240.0)).unwrap();
        assert_eq!(again.change, Change::Unchanged);
        let silent = machines_silent(&mut conn, at(fleet_settings::ONLINE_SECONDS)).unwrap();
        assert_eq!(silent.len(), 1);
        assert_eq!(silent[0].ticket, filed.ticket);
    }

    #[test]
    fn an_old_registration_of_a_reporting_machine_files_nothing() {
        let mut conn = hub::open_in_memory().unwrap();
        register(&conn, "m-old", "cygnus", at(0.0));
        register(&conn, "m-new", "cygnus", at(3_000.0));
        assert!(machines_silent(&mut conn, at(3_600.0)).unwrap().is_empty());
    }

    /// On 2026-12-03 cygnus registered under a new ID; its ticket about the old ID must close by
    /// itself, though the old ID never reports again.
    #[test]
    fn the_ticket_about_a_replaced_machine_closes_by_itself() {
        let mut conn = hub::open_in_memory().unwrap();
        let mut upkeep = crate::upkeep::Upkeep::new(None).unwrap();
        register(&conn, "m-old", "cygnus", at(0.0));
        let report = upkeep
            .pass(&mut conn, at(fleet_settings::ONLINE_SECONDS))
            .unwrap();
        assert_eq!(report.tickets_filed.len(), 1);
        let id = report.tickets_filed[0].clone();

        let mut closed = Vec::new();
        for step in 1..=10 {
            let now = at(fleet_settings::ONLINE_SECONDS + 600.0 * f64::from(step));
            register(&conn, "m-new", "cygnus", now);
            closed.extend(upkeep.pass(&mut conn, now).unwrap().tickets_closed);
        }
        assert_eq!(closed, vec![id.clone()]);
        let reason = tickets::load(&conn, &id)
            .unwrap()
            .unwrap()
            .close_reason
            .unwrap();
        assert!(reason.contains("registered again as m-new"), "{reason}");
    }

    /// A tip that waited on a machine's old ID is not waiting on anything once a new
    /// registration has replaced that ID.
    #[test]
    fn a_wait_on_a_replaced_machine_is_cleared() {
        use crate::upkeep::clearing_kinds::{self, Fault, World};
        use crate::upkeep::filing::{Filing, UPKEEP};
        use crate::upkeep::signature::Signature;

        let mut conn = hub::open_in_memory().unwrap();
        register(&conn, "m-old", "cygnus", at(0.0));
        let filing = Filing {
            signature: Signature::of_subject("m-old", "unreachable"),
            evidence: "waited".to_owned(),
            fields: TicketFields {
                title: Some("A tip waits on cygnus".to_owned()),
                ..TicketFields::default()
            },
            deps: Vec::new(),
            released: true,
            person: false,
        };
        let filed = filing::file(&mut conn, UPKEEP, &filing, at(60.0)).unwrap();
        let ticket = tickets::load(&conn, &filed.ticket).unwrap().unwrap();
        let fault = Fault::of(&ticket.metadata).unwrap();
        let verdict = |conn: &Connection, now| {
            let world = World::load(conn, now).unwrap();
            clearing_kinds::verdict(conn, &world, &fault, &ticket).unwrap()
        };
        assert_eq!(verdict(&conn, at(120.0)), Verdict::Present);

        register(&conn, "m-new", "cygnus", at(180.0));
        assert_eq!(
            verdict(&conn, at(180.0)),
            Verdict::Cleared("machine m-old registered again as m-new, which replaces it.".into())
        );
    }
}
