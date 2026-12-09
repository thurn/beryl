//! `GET /emergency` and the cloud listener's `GET /cloud/v1/emergency`: the emergency in force,
//! as an [`EmergencyReply`].
//!
//! A landing asks just before it pushes. Daemons hear the emergency in their heartbeat replies,
//! but a landing runs in a verb process that does not, and a cloud session sends no heartbeat at
//! all. On 2026-12-04 four landings that a landings-only emergency did not allow reached
//! `staging` after it was declared, because the emergency was checked only when `ignite land`
//! started, and one of them came from a cloud session that never heard of the emergency.
//!
//! `GET /emergency/history` lists the latest changes to the emergency, as an
//! [`EmergencyHistory`], for `ignite emergency history`.
//!
//! Both only read, so they need no writer's token.

use rusqlite::Connection;
use serde_json::json;

use ignite_core::protocol::emergency::{EmergencyHistory, EmergencyReply};
use ignite_core::time::Timestamp;
use ignite_store::hub::emergency;

use super::{Request, Response};

/// How many changes `GET /emergency/history` lists.
const HISTORY_ROWS: u32 = 50;

/// The response if this module owns the request: `GET /emergency` or `GET /emergency/history`.
/// A `POST /emergency` is a change and goes to the dispatch routes.
pub fn handle(conn: &mut Connection, request: &Request, now: Timestamp) -> Option<Response> {
    if request.method != "GET" {
        return None;
    }
    match request.path.as_str() {
        "/emergency" => Some(reply(conn, now)),
        "/emergency/history" => Some(match emergency::history(conn, HISTORY_ROWS) {
            Ok(events) => Response::json(200, &json!(EmergencyHistory { events })),
            Err(error) => Response::json(500, &json!({ "error": error.to_string() })),
        }),
        _ => None,
    }
}

/// The emergency in force at `now`, or `None`.
pub fn reply(conn: &Connection, now: Timestamp) -> Response {
    match emergency::in_force(conn, now) {
        Ok(emergency) => Response::json(200, &json!(EmergencyReply { emergency })),
        Err(error) => Response::json(500, &json!({ "error": error.to_string() })),
    }
}
