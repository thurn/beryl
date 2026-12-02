//! The build artifact routes (see `ignite_core::protocol::artifacts`):
//!
//! - `PUT /artifacts/<name>` streams the request body into the artifact. It needs a machine's
//!   write token and answers only on the private listener; the public one answers 405, as it
//!   does every write.
//! - `GET /artifacts/<name>` streams the artifact's bytes, on the private and public listeners.
//! - `GET /artifacts` lists the artifacts, on the private listener.
//!
//! An artifact can be over a gigabyte, more than the hub reads into memory for any request, so
//! the server hands the first two routes the connection itself ([`stream`]) before it reads a
//! body. The listing is an ordinary route ([`handle`]).

use std::io::Cursor;

use serde_json::json;

use ignite_core::protocol::artifacts::{ArtifactList, artifact_kind, media_type};

use super::{Request, Response};
use crate::artifacts::{ArtifactFiles, Refused};

/// The artifact a streamed route names, when `api` is the path of one: `/artifacts/<name>`.
pub fn streamed(api: &str) -> Option<&str> {
    api.strip_prefix("/artifacts/")
}

/// Answers `PUT` or `GET /artifacts/<name>` on `http`, reading and writing the bytes as they
/// arrive. `private` says the request came on the private listener; `authorized` checks its
/// write token, and is called only for an upload there.
pub fn stream(
    http: &mut tiny_http::Request,
    name: &str,
    private: bool,
    authorized: impl FnOnce(&tiny_http::Request) -> bool,
    files: &ArtifactFiles,
) -> tiny_http::ResponseBox {
    let method = http.method().as_str().to_owned();
    if artifact_kind(name).is_none() {
        let status = if method == "PUT" { 400 } else { 404 };
        return failure(
            status,
            "not an artifact name: <kind>-<key>.tar.zst or .tar.gz, the kind lowercase letters, \
             digits and hyphens, the key letters and digits",
        );
    }
    match method.as_str() {
        "GET" | "HEAD" => download(name, files),
        "PUT" if private => {
            if !authorized(http) {
                return failure(401, "Missing or unknown token");
            }
            let length = http.body_length().map(|length| length as u64);
            match files.write(name, http.as_reader(), length) {
                Ok(bytes) => json(200, &json!({ "name": name, "bytes": bytes })),
                Err(Refused::Full(message)) => failure(507, &message),
                Err(Refused::Short { expected, received }) => failure(
                    400,
                    &format!("the body ended after {received} of its {expected} bytes"),
                ),
                Err(Refused::Io(error)) => failure(500, &format!("storing the artifact: {error}")),
            }
        }
        "PUT" => failure(405, "this listener is read-only"),
        _ => failure(405, "use GET or PUT for /artifacts/<name>"),
    }
}

fn download(name: &str, files: &ArtifactFiles) -> tiny_http::ResponseBox {
    match files.open(name) {
        Ok((file, bytes)) => {
            let headers = [
                ("Content-Type", media_type(name)),
                ("X-Content-Type-Options", "nosniff"),
                // An artifact's name changes with its contents, but an upload may replace a
                // broken one under the same name, so caches check back.
                ("Cache-Control", "no-cache"),
            ]
            .into_iter()
            .filter_map(|(field, value)| tiny_http::Header::from_bytes(field, value).ok())
            .collect();
            let length = usize::try_from(bytes).ok();
            tiny_http::Response::new(200.into(), headers, file, length, None).boxed()
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            failure(404, &format!("no artifact {name}"))
        }
        Err(error) => failure(500, &error.to_string()),
    }
}

/// `GET /artifacts`, the list of artifacts, on the private listener only.
pub fn handle(request: &Request, private: bool, files: &ArtifactFiles) -> Option<Response> {
    if request.path != "/artifacts" {
        return None;
    }
    if !private {
        return Some(Response::json(404, &json!({ "error": "Unknown route" })));
    }
    if !matches!(request.method.as_str(), "GET" | "HEAD") {
        let error = json!({ "error": "use GET for /artifacts" });
        return Some(Response::json(405, &error));
    }
    Some(match files.list() {
        Ok(artifacts) => Response::json(
            200,
            &json!(ArtifactList {
                artifacts,
                budget_bytes: files.budget(),
            }),
        ),
        Err(error) => Response::json(500, &json!({ "error": error.to_string() })),
    })
}

fn failure(status: u16, message: &str) -> tiny_http::ResponseBox {
    json(status, &json!({ "error": message }))
}

fn json(status: u16, value: &serde_json::Value) -> tiny_http::ResponseBox {
    let body = serde_json::to_vec(value).unwrap_or_default();
    let length = body.len();
    let header = tiny_http::Header::from_bytes("Content-Type", "application/json").ok();
    tiny_http::Response::new(
        status.into(),
        header.into_iter().collect(),
        Cursor::new(body),
        Some(length),
        None,
    )
    .boxed()
}
