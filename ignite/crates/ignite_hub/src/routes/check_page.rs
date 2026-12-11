//! JSON response bounds for paged check history and frozen tip costs.

use ignite_core::ids::CheckName;
use ignite_core::protocol::hub::{CHECK_PAGE_BYTES, CHECK_STATS_PAGE_SIZE, CheckStats};
use ignite_store::hub::checks;
use rusqlite::Connection;
use serde::Serialize;

use super::Response;
use super::checks::{failure, store_failure};

/// Answers both the private and cloud history routes. The old reply is kept for clients
/// that omit `limit`. An empty `area=` asks for states and costs without area counts.
pub(super) fn stats(conn: &Connection, query: &[(String, String)]) -> Result<Response, Response> {
    let param = |name| {
        query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    let family = param("family").ok_or_else(|| failure(400, "missing the family parameter"))?;
    let areas: Vec<&str> = query
        .iter()
        .filter(|(key, _)| key == "area")
        .map(|(_, value)| value.as_str())
        .collect();
    let filter = (!areas.is_empty()).then_some(areas.as_slice());
    // `day` (days since the Unix epoch) asks for the record as it stood at that day's start,
    // which tip verification scores from (see `checks::stats_for_day`).
    let day: Option<i64> = param("day")
        .map(str::parse)
        .transpose()
        .map_err(|_| failure(400, "invalid day"))?;
    // `platform` (empty for portable checks) asks for each check's newest result on it, read
    // as it is now even with `day` (see `checks::fill_last_results`).
    let platform = param("platform");
    let fill = |checks: &mut [CheckStats]| match platform {
        Some(platform) => {
            checks::fill_last_results(conn, checks, platform).map_err(|e| store_failure(&e))
        }
        None => Ok(()),
    };
    let Some(requested) = param("limit") else {
        let mut reply = match day {
            Some(day) => checks::stats_for_day(conn, family, filter, day),
            None => checks::stats_for(conn, family, filter),
        }
        .map_err(|e| store_failure(&e))?;
        fill(&mut reply.checks)?;
        return Ok(Response::json(200, &serde_json::json!(reply)));
    };
    let requested = requested
        .parse()
        .map_err(|_| failure(400, "invalid page limit"))?;
    let after: Option<CheckName> = param("after")
        .map(str::parse)
        .transpose()
        .map_err(|e| failure(400, &format!("{e}")))?;
    reply(limit(requested, CHECK_STATS_PAGE_SIZE)?, |limit| {
        let mut page = checks::stats_page(conn, family, filter, after.as_ref(), limit, day)
            .map_err(|e| store_failure(&e))?;
        fill(&mut page.reply.checks)?;
        Ok(page)
    })
}

pub(super) fn limit(requested: usize, max: usize) -> Result<usize, Response> {
    if requested == 0 {
        return Err(failure(400, "the page limit must be positive"));
    }
    Ok(requested.min(max))
}

/// A row limit usually suffices, but names and area counts vary in size. Build a shorter
/// page if its serialized body would exceed the response limit.
pub(super) fn reply<T: Serialize>(
    limit: usize,
    build: impl FnMut(usize) -> Result<T, Response>,
) -> Result<Response, Response> {
    bounded(limit, CHECK_PAGE_BYTES, build)
}

fn bounded<T: Serialize>(
    mut limit: usize,
    bytes: usize,
    mut build: impl FnMut(usize) -> Result<T, Response>,
) -> Result<Response, Response> {
    loop {
        let page = build(limit)?;
        let body = serde_json::to_vec(&page).map_err(|e| failure(500, &e.to_string()))?;
        if body.len() <= bytes {
            return Ok(Response {
                status: 200,
                content_type: "application/json",
                body,
                headers: Vec::new(),
            });
        }
        if limit == 1 {
            return Err(failure(413, "one check record exceeds the page size"));
        }
        limit /= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_pages_shrink_to_fit_the_serialized_response_limit() {
        let build = |limit| Ok(vec!["a\nb"; limit]);
        let response = bounded(4, 15, build).unwrap();
        assert_eq!(response.body, br#"["a\nb","a\nb"]"#);
        assert_eq!(bounded(4, 1, build).unwrap_err().status, 413);
    }
}
