//! A cloud session's claim and bundle while another connection holds the database's write lock.
//! The hub answers both with the retryable 503 before it changes anything, and both succeed
//! with the same session once the lock is released.

use std::path::Path;
use std::time::Duration;

use ignite_core::protocol::cloud::{CloudFailure, RETRYABLE_STATUS};
use ignite_hub::attachments::AttachmentFiles;
use ignite_hub::routes::Response;
use ignite_hub::routes::cloud::{self, BundleTarget, CloudCall, CloudFiles};
use ignite_store::hub::cloud_tokens::{self, Grant};

use super::support::*;

/// Runs a cloud route on `conn`, as the cloud listener runs it.
fn call(
    conn: &mut rusqlite::Connection,
    dir: &Path,
    grant: &Grant,
    method: &str,
    path: &str,
    body: &[u8],
) -> Response {
    let attachments = AttachmentFiles::new(dir.join("attachments"), 1 << 20);
    let target = BundleTarget {
        repo: dir.join("checkout"),
        remote: "origin".to_owned(),
        saved_prefix: "ignite/".to_owned(),
        staging: "staging".to_owned(),
        master: "master".to_owned(),
    };
    let files = CloudFiles {
        attachments: &attachments,
        transcripts: &dir.join("transcripts"),
        bundles: &dir.join("bundles"),
        target: Some(&target),
        test_paths: &[],
    };
    let full = format!("/cloud/v1{path}");
    let call = CloudCall {
        route: cloud::route_of(method, &full).unwrap(),
        path,
        query: &[],
        grant: Some(grant),
        body,
    };
    cloud::handle(conn, &call, &files, now())
}

fn bundle_bytes(conn: &rusqlite::Connection, grant: &Grant) -> i64 {
    conn.query_row(
        "SELECT bundle_bytes FROM cloud_tokens WHERE hash = ?1",
        [&grant.hash],
        |row| row.get(0),
    )
    .unwrap()
}

fn assert_retryable(response: &Response) {
    assert_eq!(response.status, RETRYABLE_STATUS);
    let failure: CloudFailure = serde_json::from_slice(&response.body).unwrap();
    assert!(failure.retryable, "{failure:?}");
}

#[test]
fn a_busy_database_answers_a_claim_and_a_bundle_that_may_be_sent_again() {
    let hubs = Hubs::start("busy");
    let id = hubs.create("Cloud work", None);
    let tokens = hubs.session(&id);
    let work = Some(tokens.work.as_str());
    git(&hubs.dir, &["clone", "--quiet", "remote.git", "worker"]);
    let worker = hubs.dir.join("worker");
    git(
        &worker,
        &["commit", "--quiet", "--allow-empty", "-m", "work"],
    );
    git(
        &worker,
        &[
            "bundle",
            "create",
            "--quiet",
            "../w.bundle",
            "origin/main..HEAD",
        ],
    );
    let bundle = std::fs::read(hubs.dir.join("w.bundle")).unwrap();

    // Two connections: the route's, which waits for no lock, and one holding the write lock.
    let mut route = hubs.db();
    route.busy_timeout(Duration::ZERO).unwrap();
    let holder = hubs.db();
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    let grant = cloud_tokens::verify(&route, &tokens.work, now())
        .unwrap()
        .unwrap();

    let claimed = call(
        &mut route,
        &hubs.dir,
        &grant,
        "POST",
        "/claim",
        br#"{"tree":"checkout"}"#,
    );
    assert_retryable(&claimed);
    let stored = call(&mut route, &hubs.dir, &grant, "PUT", "/bundle", &bundle);
    assert_retryable(&stored);
    // Neither changed anything: the session's claim recorded no tree on the ticket the hub
    // claimed for it at its launch, nothing counts against the quota, and the saved-work ref
    // does not exist.
    let tree: Option<String> = holder
        .query_row("SELECT tree FROM tickets WHERE id = ?1", [&id], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(tree, None);
    assert_eq!(bundle_bytes(&holder, &grant), 0);
    let saved = format!("ignite/{id}");
    let remote_ref = format!("refs/heads/{saved}");
    assert_eq!(
        git(&hubs.dir.join("remote.git"), &["for-each-ref", &remote_ref]),
        ""
    );
    holder.execute_batch("ROLLBACK").unwrap();

    // Once the lock is released, the same session's claim and bundle succeed.
    let claimed = hubs.cloud("POST", "/claim", work, br#"{"tree":"checkout"}"#);
    assert_eq!(claimed.status, 200, "{}", claimed.text());
    assert_eq!(claimed.json()["ticket"]["assignee"], SESSION);
    let stored = hubs.cloud("PUT", "/bundle", work, &bundle);
    assert_eq!(stored.status, 200, "{}", stored.text());
    assert_eq!(stored.json()["saved"], saved.as_str());
    assert_eq!(bundle_bytes(&hubs.db(), &grant), bundle.len() as i64);
    assert_ne!(
        git(&hubs.dir.join("remote.git"), &["for-each-ref", &remote_ref]),
        ""
    );
}
