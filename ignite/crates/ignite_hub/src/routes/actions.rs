//! The dashboard's action buttons (see `ignite_core::actions`):
//!
//! - `GET /actions`: the buttons from `[actions]` in `ignite.toml`, each with its newest run and
//!   the step lengths of its last run that succeeded, for the settings menu.
//! - `POST /actions/runs` with `{"action": "<id>"}`: a person presses a button. The dashboard
//!   writes it as the Tailscale user (see `crate::auth`). It answers 409 with the run in
//!   progress when the action is already running, whether a press or its schedule started it.
//! - `POST /actions/progress`: the machine running a run reports on it, with its token.
//! - `GET /actions/runs/<id>/log`: the end of a finished run's output, as plain text.
//!
//! None of these is in [`crate::server::PUBLIC_API`], so the public listener answers 404 and
//! the settings menu there shows no buttons.

use rusqlite::Connection;
use serde::Deserialize;
use serde_json::json;

use ignite_core::actions::{ActionButton, ActionProgress, Actions, ActionsView};
use ignite_core::time::Timestamp;
use ignite_store::StoreError;
use ignite_store::hub::{action_runs, fleet};

use super::{Request, Response};

/// The response if this module owns the request's path.
pub fn handle(
    conn: &mut Connection,
    request: &Request,
    actions: &Actions,
    now: Timestamp,
) -> Option<Response> {
    let rest = request.path.strip_prefix("/actions")?;
    Some(match (request.method.as_str(), rest) {
        ("GET", "") => view(conn, actions, now).map_or_else(
            |error| store_failure(&error),
            |view| Response::json(200, &json!(view)),
        ),
        ("POST", "/runs") => press(conn, request, actions, now),
        ("POST", "/progress") => progress(conn, request, now),
        ("GET", path) if path.starts_with("/runs/") && path.ends_with("/log") => {
            let id = &path["/runs/".len()..path.len() - "/log".len()];
            log(conn, id)
        }
        _ => failure(404, "Unknown route"),
    })
}

/// What the settings menu shows.
pub fn view(
    conn: &Connection,
    actions: &Actions,
    now: Timestamp,
) -> ignite_store::Result<ActionsView> {
    let buttons = actions
        .run
        .iter()
        .map(|action| {
            Ok(ActionButton {
                id: action.id.clone(),
                label: action.label.clone(),
                machine: action.machine.clone(),
                steps: action.steps.clone(),
                estimate: action_runs::estimate(conn, &action.id)?,
                latest: action_runs::latest(conn, &action.id, now)?,
            })
        })
        .collect::<ignite_store::Result<_>>()?;
    Ok(ActionsView {
        heading: actions.heading.clone(),
        buttons,
        now,
    })
}

#[derive(Deserialize)]
struct Press {
    action: String,
}

fn press(conn: &Connection, request: &Request, actions: &Actions, now: Timestamp) -> Response {
    let Some(writer) = &request.writer else {
        return failure(401, "pressing a button needs the private dashboard");
    };
    let press: Press = match serde_json::from_slice(&request.body) {
        Ok(press) => press,
        Err(error) => return failure(400, &format!("bad request body: {error}")),
    };
    let Some(action) = actions.find(&press.action) else {
        return failure(404, &format!("no action is called {}", press.action));
    };
    match action_runs::request(conn, &action.id, &action.machine, &writer.actor, now) {
        Ok(Ok(run)) => Response::json(202, &json!(run)),
        Ok(Err(busy)) => Response::json(
            409,
            &json!({
                "error": format!("{} is already running on {}", busy.action, busy.machine),
                "run": busy,
            }),
        ),
        Err(error) => store_failure(&error),
    }
}

fn progress(conn: &Connection, request: &Request, now: Timestamp) -> Response {
    let Some(writer) = &request.writer else {
        return failure(401, "writes need a registered machine's token");
    };
    let report: ActionProgress = match serde_json::from_slice(&request.body) {
        Ok(report) => report,
        Err(error) => return failure(400, &format!("bad request body: {error}")),
    };
    // Actions name machines as `ignite.toml` does, by name rather than by ID.
    let name = match fleet::name_of(conn, writer.machine.as_str()) {
        Ok(Some(name)) => name,
        Ok(None) => return failure(403, &format!("{} is not registered", writer.machine)),
        Err(error) => return store_failure(&error),
    };
    match action_runs::progress(conn, &name, &report, now) {
        Ok(run) => Response::json(200, &json!(run)),
        Err(StoreError::Rejected(message)) => failure(403, &message),
        Err(error) => store_failure(&error),
    }
}

fn log(conn: &Connection, id: &str) -> Response {
    let Ok(id) = id.parse::<i64>() else {
        return failure(404, "Unknown route");
    };
    match action_runs::log(conn, id) {
        Ok(Some(log)) => Response {
            status: 200,
            content_type: "text/plain; charset=utf-8",
            body: log.into_bytes(),
            headers: vec![("Cache-Control", "no-store".to_owned())],
        },
        Ok(None) => failure(404, "the run has no log yet"),
        Err(error) => store_failure(&error),
    }
}

fn store_failure(error: &StoreError) -> Response {
    match error {
        StoreError::NotFound(message) => failure(404, message),
        other => failure(500, &other.to_string()),
    }
}

fn failure(status: u16, message: &str) -> Response {
    Response::json(status, &json!({ "error": message }))
}
