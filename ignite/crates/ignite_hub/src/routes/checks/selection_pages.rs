//! Bounded reads of the frozen decisions shared by tip verifiers.

use ignite_core::config::Os;
use ignite_core::ids::Commit;
use ignite_core::tipround::TIP_SELECTION_PAGE_SIZE;
use ignite_store::hub::tip_coverage;
use rusqlite::Connection;
use serde_json::json;

use super::{Request, Response, failure, store_failure};
use crate::routes::check_page;

pub(super) fn read(conn: &Connection, request: &Request) -> Result<Response, Response> {
    let commit = request
        .param("commit")
        .and_then(|value| Commit::new(value).ok())
        .ok_or_else(|| failure(400, "a commit is required"))?;
    if request.path == "/tips/selection/summary" {
        let summary =
            tip_coverage::selection_summary(conn, &commit).map_err(|e| store_failure(&e))?;
        return Ok(Response::json(200, &json!(summary)));
    }

    let snapshot = request
        .param("snapshot")
        .ok_or_else(|| failure(400, "a selection snapshot is required"))?;
    let platform = match request.param("partition") {
        Some("portable") => None,
        Some("macos") => Some(Os::Macos),
        Some("windows") => Some(Os::Windows),
        Some("linux") => Some(Os::Linux),
        _ => return Err(failure(400, "a selection partition is required")),
    };
    let offset: u32 = request
        .param("offset")
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| failure(400, "a valid page offset is required"))?;
    check_page::reply(TIP_SELECTION_PAGE_SIZE, |limit| {
        tip_coverage::selection_page(conn, &commit, snapshot, platform, offset, limit)
            .map_err(|e| store_failure(&e))?
            .ok_or_else(|| failure(409, "the selection snapshot or partition is unavailable"))
    })
}
