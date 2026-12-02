//! Cloud workers' routes: everything the hub's cloud listener serves, and the private routes the
//! launcher daemon calls (see [`ignite_core::protocol::cloud`]).
//!
//! The cloud listener answers only the (method, path) pairs in
//! [`ignite_core::protocol::cloud::CLOUD_ROUTES`] and 404 to every other request, before it opens
//! a database connection or reads a body. These routes never go through the private listener's
//! `writer` or `auth::authorize`, so a machine token or an `X-Actor` header means nothing here.
//! Each listed route answers 501 until its handler is written.

use serde_json::json;

use ignite_core::protocol::cloud::{SESSIONS_ROUTE, cloud_route};

use super::{Request, Response};

/// The cloud listener's answer to `method` on the decoded request path `path`.
pub fn answer(method: &str, path: &str) -> Response {
    match cloud_route(method, path) {
        Some(_) => not_implemented(),
        // Not cached, so a cache never keeps the refusal of a route added later.
        None => Response::json(404, &json!({ "error": "Unknown route" }))
            .with_header("Cache-Control", "no-store".to_owned()),
    }
}

/// The launcher's routes on the private listener: registering a session it started
/// (`POST /cloud/sessions`) and reading or recording a tier's routine
/// (`GET` or `PUT /cloud/routines/<tier>`). `None` for any other path.
pub fn handle_private(request: &Request) -> Option<Response> {
    let method = request.method.as_str();
    let routine = request
        .path
        .strip_prefix("/cloud/routines/")
        .is_some_and(|tier| !tier.is_empty() && !tier.contains('/'));
    let known = (method == "POST" && request.path == SESSIONS_ROUTE)
        || (matches!(method, "GET" | "PUT") && routine);
    known.then(not_implemented)
}

fn not_implemented() -> Response {
    Response::json(501, &json!({ "error": "not implemented yet" }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ignite_core::protocol::cloud::{CLOUD_PREFIX, CLOUD_ROUTES};

    #[test]
    fn listed_routes_answer_501_and_everything_else_404() {
        for route in CLOUD_ROUTES {
            let path = format!("{CLOUD_PREFIX}{}", route.path.replace("{id}", "T1.2"))
                .replace("{name}", "shot.png");
            assert_eq!(answer(route.method, &path).status, 501, "{path}");
        }
        for (method, path) in [
            ("GET", "/"),
            ("GET", "/test/api/feed"),
            ("POST", "/test/api/batch"),
            ("GET", "/cirrus.css"),
            ("DELETE", "/cloud/v1/bundle"),
            ("GET", "/cloud/v1/exchange"),
        ] {
            assert_eq!(answer(method, path).status, 404, "{method} {path}");
        }
    }
}
