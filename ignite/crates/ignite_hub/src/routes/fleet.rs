//! The fleet settings, recent changes, registered machines and provider usage.

use rusqlite::{Connection, TransactionBehavior};
use serde_json::json;

use ignite_core::config::{Config, Os};
use ignite_core::fleet::{
    FleetMachine, FleetSettings, FleetUpdate, FleetView, MachineSetting, ProviderSetting,
};
use ignite_core::time::Timestamp;
use ignite_store::hub::fleet_settings::{self, PutOutcome};
use ignite_store::hub::rows::Machine;
use ignite_store::hub::{capacity, fleet, machine_snapshots, machine_speeds, provider_usage};
use ignite_store::{Result, StoreError};

use super::{Request, Response};

pub fn handle(conn: &mut Connection, request: &Request, now: Timestamp) -> Option<Response> {
    if request.path != "/fleet" {
        return None;
    }
    Some(match request.method.as_str() {
        "GET" => view(conn, now).map_or_else(
            |error| failure(500, &error.to_string()),
            |view| Response::json(200, &json!(view)),
        ),
        "PUT" => update(conn, request, now),
        _ => failure(405, "use GET or PUT for /fleet"),
    })
}

fn view(conn: &mut Connection, now: Timestamp) -> Result<FleetView> {
    // A read-only snapshot keeps the settings, audit log and holds consistent while
    // allowing operators to write from other connections.
    let snapshot = conn.transaction_with_behavior(TransactionBehavior::Deferred)?;
    let machines = fleet::machines(&snapshot)?;
    let view = view_in_snapshot(&snapshot, &machines, now)?;
    snapshot.commit()?;
    Ok(view)
}

/// Read the same Fleet data for the API and the dashboard, inside the caller's snapshot.
pub(crate) fn view_in_snapshot(
    conn: &Connection,
    machines: &[Machine],
    now: Timestamp,
) -> Result<FleetView> {
    let settings = fleet_settings::settings(conn)?;
    let changes = fleet_settings::changes(conn, 20)?;
    let mut reports = capacity::latest(conn, now)?;
    let speeds = machine_speeds::speeds(conn, &settings)?;
    let machines = machines
        .iter()
        .map(|machine| {
            let id = machine.id.parse().map_err(invalid)?;
            Ok(FleetMachine {
                capacity: reports.remove(&id),
                id,
                name: machine.name.clone(),
                os: match machine.os.as_str() {
                    "macos" => Os::Macos,
                    "windows" => Os::Windows,
                    "linux" => Os::Linux,
                    other => return Err(invalid(format!("unknown machine OS {other}"))),
                },
                last_seen: machine.last_seen.parse().map_err(invalid)?,
                snapshot: machine_snapshots::latest(conn, &machine.id)?,
                speed: speeds
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(&machine.name))
                    .map(|(_, speed)| *speed),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let mut usage = provider_usage::latest(conn)?;
    usage.extend(provider_usage::monthly(conn, &settings, now)?);
    let holds = provider_usage::held(conn, &settings, now)?;
    Ok(FleetView {
        settings,
        changes,
        machines,
        usage,
        holds,
        cloud: super::dispatch::cloud_status(conn, now)?,
    })
}

fn update(conn: &mut Connection, request: &Request, now: Timestamp) -> Response {
    let Some(writer) = &request.writer else {
        return failure(
            401,
            "fleet writes need a machine token or a dashboard login",
        );
    };
    let mut update: FleetUpdate = match serde_json::from_slice(&request.body) {
        Ok(update) => update,
        Err(error) => return failure(400, &error.to_string()),
    };
    // An older fleet client sends `settings.cloud` without `codex_sessions`; keep the stored
    // value rather than resetting it to 0.
    let omits_codex = serde_json::from_slice::<serde_json::Value>(&request.body)
        .ok()
        .and_then(|value| value.get("settings")?.get("cloud")?.as_object().cloned())
        .is_some_and(|cloud| !cloud.contains_key("codex_sessions"));
    if omits_codex
        && let Some(cloud) = update.settings.cloud.as_mut()
        && let Ok(current) = fleet_settings::settings(conn)
    {
        cloud.codex_sessions = current.cloud().codex_sessions;
    }
    match fleet_settings::put(conn, update.version, update.settings, &writer.actor, now) {
        Ok(PutOutcome::Stored(settings)) => Response::json(200, &json!(settings)),
        Ok(PutOutcome::Conflict(settings)) => Response::json(409, &json!(settings)),
        Err(StoreError::Rejected(message)) => failure(400, &message),
        Err(error) => failure(500, &error.to_string()),
    }
}

/// Records defaults for the configured machines and providers on the hub's first start.
pub(crate) fn seed(conn: &mut Connection, config: &Config, now: Timestamp) -> Result<()> {
    if fleet_settings::settings(conn)?.version != 0 {
        return Ok(());
    }
    // Another hub may have seeded the database since the read. Its settings win.
    fleet_settings::put(conn, 0, initial_settings(config), "ignite.toml", now)?;
    Ok(())
}

fn initial_settings(config: &Config) -> FleetSettings {
    FleetSettings {
        machines: config
            .machine
            .keys()
            .map(|name| (name.clone(), MachineSetting::default()))
            .collect(),
        providers: config
            .pool
            .cli
            .keys()
            .map(|name| (name.clone(), ProviderSetting::default()))
            .collect(),
        ..FleetSettings::default()
    }
}

fn invalid(error: impl std::fmt::Display) -> StoreError {
    StoreError::Invalid(error.to_string())
}

fn failure(status: u16, message: &str) -> Response {
    Response::json(status, &json!({"error": message}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::Writer;
    use ignite_core::ids::MachineId;
    use ignite_store::hub;

    fn put_freeze(conn: &mut Connection, actor: &str, enabled: bool) -> Response {
        let mut settings = fleet_settings::settings(conn).unwrap();
        let version = settings.version;
        settings.freeze_landings = Some(enabled);
        let request = Request {
            method: "PUT".into(),
            path: "/fleet".into(),
            query: Vec::new(),
            headers: Vec::new(),
            body: serde_json::to_vec(&FleetUpdate { version, settings }).unwrap(),
            writer: Some(Writer {
                machine: MachineId::new("m-1").unwrap(),
                actor: actor.into(),
            }),
        };
        handle(conn, &request, Timestamp::EPOCH).unwrap()
    }

    #[test]
    fn only_a_person_may_switch_the_landings_freeze_on_or_off() {
        let mut conn = hub::open_in_memory().unwrap();
        for worker in [
            "cli-claude-1234",
            "cli-codex-5678",
            "cloud-1",
            "ignite-upkeep",
        ] {
            let reply = put_freeze(&mut conn, worker, false);
            assert_eq!(reply.status, 400, "worker {worker} should be refused");
            assert!(fleet_settings::settings(&conn).unwrap().freeze_landings());
        }
        let reply = put_freeze(&mut conn, "thurn", false);
        assert_eq!(reply.status, 200);
        assert!(!fleet_settings::settings(&conn).unwrap().freeze_landings());
        let changes = fleet_settings::changes(&conn, 5).unwrap();
        assert_eq!(changes[0].actor, "thurn");
        assert_eq!(changes[0].summary, "automatic landings freeze: disabled");

        // A worker editing another setting keeps the stored freeze_landings value intact.
        let mut other = fleet_settings::settings(&conn).unwrap();
        let version = other.version;
        other.freeze_landings = None;
        other.providers.entry("codex".into()).or_default().share = 10;
        let reply = handle(
            &mut conn,
            &Request {
                method: "PUT".into(),
                path: "/fleet".into(),
                query: Vec::new(),
                headers: Vec::new(),
                body: serde_json::to_vec(&FleetUpdate {
                    version,
                    settings: other,
                })
                .unwrap(),
                writer: Some(Writer {
                    machine: MachineId::new("m-1").unwrap(),
                    actor: "cli-claude-1234".into(),
                }),
            },
            Timestamp::EPOCH,
        )
        .unwrap();
        assert_eq!(reply.status, 200);
        assert!(!fleet_settings::settings(&conn).unwrap().freeze_landings());

        let reply = put_freeze(&mut conn, "thurn", true);
        assert_eq!(reply.status, 200);
        assert!(fleet_settings::settings(&conn).unwrap().freeze_landings());
    }
}
