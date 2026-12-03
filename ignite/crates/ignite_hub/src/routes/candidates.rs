//! The release candidate routes (see `ignite_core::protocol::hub::CandidateVerdict`):
//!
//! - `POST /candidates` stores one candidate run's verdict for its commit and platform,
//!   replacing an older run's.
//! - `POST /candidates/size` stores a release build's size report beside the verdict for its
//!   commit and platform. With no verdict there it answers 409 and stores nothing.
//! - `GET /candidates?commit=<sha>` answers what the hub holds for the commit, one record per
//!   platform, for `ignite candidate status`.
//!
//! The two `POST` routes write, so they need a registered machine's token (HTTP 401 otherwise).
//! None of these routes is in `crate::server::PUBLIC_API`, so only the private listener
//! answers them.

use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde_json::json;

use ignite_core::protocol::hub::{CandidateRecords, CandidateSize, CandidateVerdict};
use ignite_store::hub::candidates;

use super::{Request, Response};

/// The response if this module owns the request's path.
pub fn handle(conn: &Connection, request: &Request) -> Option<Response> {
    let method = match request.path.as_str() {
        "/candidates" if request.method == "GET" => "GET",
        "/candidates" | "/candidates/size" => "POST",
        _ => return None,
    };
    if request.method != method {
        return Some(failure(405, &format!("use {method} for {}", request.path)));
    }
    if method == "POST" && request.writer.is_none() {
        return Some(failure(401, "writes need a registered machine's token"));
    }
    let answer = match request.path.as_str() {
        "/candidates" if method == "GET" => read(conn, request),
        "/candidates" => body::<CandidateVerdict>(request).and_then(|verdict| {
            candidates::record(conn, &verdict)
                .map(|stored| Response::json(200, &json!({ "stored": stored })))
                .map_err(|e| failure(500, &e.to_string()))
        }),
        _ => body::<CandidateSize>(request).and_then(|size| {
            match candidates::record_size(conn, &size) {
                Ok(true) => Ok(Response::json(200, &json!({ "stored": true }))),
                Ok(false) => Err(failure(
                    409,
                    &format!(
                        "no candidate verdict is stored for {} on {}",
                        size.commit, size.platform
                    ),
                )),
                Err(e) => Err(failure(500, &e.to_string())),
            }
        }),
    };
    Some(answer.unwrap_or_else(|response| response))
}

fn read(conn: &Connection, request: &Request) -> Result<Response, Response> {
    let commit = request
        .param("commit")
        .filter(|commit| !commit.is_empty())
        .ok_or_else(|| failure(400, "name a commit: /candidates?commit=<sha>"))?;
    let records = candidates::for_commit(conn, commit).map_err(|e| failure(500, &e.to_string()))?;
    Ok(Response::json(200, &json!(CandidateRecords { records })))
}

fn failure(status: u16, message: &str) -> Response {
    Response::json(status, &json!({ "error": message }))
}

fn body<T: DeserializeOwned>(request: &Request) -> Result<T, Response> {
    serde_json::from_slice(&request.body)
        .map_err(|error| failure(400, &format!("bad request body: {error}")))
}

#[cfg(test)]
mod tests {
    use ignite_core::config::Os;
    use ignite_core::ids::MachineId;
    use ignite_core::protocol::hub::{CandidateOutcome, CandidateSizeFile, CandidateSizeReport};
    use ignite_core::time::Timestamp;
    use ignite_store::hub;

    use super::*;
    use crate::auth::Writer;

    fn request(method: &str, path: &str, body: &impl serde::Serialize) -> Request {
        Request {
            method: method.to_owned(),
            path: path.to_owned(),
            query: Vec::new(),
            writer: Some(Writer {
                machine: MachineId::new("m-1").unwrap(),
                actor: "daemon".to_owned(),
            }),
            body: serde_json::to_vec(body).unwrap(),
            headers: Vec::new(),
        }
    }

    fn verdict() -> CandidateVerdict {
        CandidateVerdict {
            commit: "abcd1234".parse().unwrap(),
            platform: Os::Windows,
            outcome: CandidateOutcome::Fail,
            failing: vec!["unit:a".parse().unwrap()],
            skipped_flaky: Vec::new(),
            missing: Vec::new(),
            machine: "m-1".parse().unwrap(),
            started: None,
            at: Timestamp::EPOCH,
        }
    }

    fn size() -> CandidateSize {
        CandidateSize {
            commit: "abcd1234".parse().unwrap(),
            platform: Os::Windows,
            report: CandidateSizeReport {
                files: vec![CandidateSizeFile {
                    path: "game.dll".to_owned(),
                    raw: 10,
                    compressed: 4,
                    group: None,
                }],
            },
        }
    }

    fn read_back(conn: &Connection) -> CandidateRecords {
        let mut asked = request("GET", "/candidates", &());
        asked.writer = None;
        asked.query = vec![("commit".to_owned(), "abcd1234".to_owned())];
        let reply = handle(conn, &asked).unwrap();
        assert_eq!(reply.status, 200);
        serde_json::from_slice(&reply.body).unwrap()
    }

    #[test]
    fn writes_need_a_token_and_reads_answer_what_was_stored() {
        let conn = hub::open_in_memory().unwrap();
        for path in ["/candidates", "/candidates/size"] {
            let mut anonymous = request("POST", path, &verdict());
            anonymous.writer = None;
            assert_eq!(handle(&conn, &anonymous).unwrap().status, 401, "{path}");
        }
        assert!(read_back(&conn).records.is_empty());

        // A size report before any verdict is refused.
        let early = handle(&conn, &request("POST", "/candidates/size", &size())).unwrap();
        assert_eq!(early.status, 409);

        let stored = handle(&conn, &request("POST", "/candidates", &verdict())).unwrap();
        assert_eq!(stored.status, 200);
        let sized = handle(&conn, &request("POST", "/candidates/size", &size())).unwrap();
        assert_eq!(sized.status, 200);
        let records = read_back(&conn).records;
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].verdict, verdict());
        assert_eq!(records[0].size, Some(size().report));

        let unnamed = handle(&conn, &request("GET", "/candidates", &())).unwrap();
        assert_eq!(unnamed.status, 400);
        let wrong = handle(&conn, &request("PUT", "/candidates/size", &())).unwrap();
        assert_eq!(wrong.status, 405);
    }
}
