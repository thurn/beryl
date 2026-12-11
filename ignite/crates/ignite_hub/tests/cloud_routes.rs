//! The cloud listener's routes against real listeners: a session trades its one-time code for
//! a work and a report token, the work token reads, comments on, tells and files tickets as a
//! fleet worker does and claims, saves, lands and closes only its own, reads but never writes the
//! result cache and check history, stores records only as its own session, the report token
//! only reports,
//! and an expired or revoked token gets 401.

use std::io::Write;
use std::net::TcpStream;

use serde_json::{Value, json};

use ignite_core::ids::{CloudSessionId, TicketId};
use ignite_store::hub::cloud_tokens;

#[path = "cloud_routes/support.rs"]
mod support;

#[path = "cloud_routes/baseline.rs"]
mod baseline;

#[path = "cloud_routes/busy.rs"]
mod busy;

#[path = "cloud_routes/close.rs"]
mod close;

#[path = "cloud_routes/gate_failure.rs"]
mod gate_failure;

#[path = "cloud_routes/own_ticket_updates.rs"]
mod own_ticket_updates;

#[path = "cloud_routes/registry.rs"]
mod registry;

#[path = "cloud_routes/review_follow_ups.rs"]
mod review_follow_ups;

use support::*;

#[test]
fn a_code_works_once_and_expires() {
    let hubs = Hubs::start("code");
    let id = hubs.create("Cloud work", None);
    // Before the launcher registers its session, the code is refused.
    let code = hubs.mint(&id, 0.0);
    assert_eq!(hubs.exchange(&code).status, 401);
    hubs.register(&id);
    let first = hubs.exchange(&code);
    assert_eq!(first.status, 200, "{}", first.text());
    assert_eq!(hubs.exchange(&code).status, 401, "a code trades once");
    assert_eq!(hubs.exchange("igcc_00").status, 401);
    // A code minted 15 minutes ago can no longer be registered or traded.
    let old = hubs.mint(&id, cloud_tokens::CODE_SECONDS);
    assert_eq!(hubs.register(&id)["accepted"], false);
    assert_eq!(hubs.exchange(&old).status, 401);
    // A refusal says nothing about why.
    assert_eq!(hubs.exchange(&old).body, b"{}");
}

#[test]
fn a_work_token_works_on_tickets_as_a_fleet_worker_does() {
    let hubs = Hubs::start("work");
    let epic = hubs.create("The epic", None);
    let id = hubs.create("Cloud work", Some(&epic));
    let sibling = hubs.create("Someone else's", Some(&epic));
    let other = hubs.create("Unrelated", None);
    let tokens = hubs.session(&id);
    let work = Some(tokens.work.as_str());

    // Any ticket reads, as on the private listener.
    for readable in [&id, &epic, &sibling, &other] {
        let reply = hubs.cloud("GET", &format!("/tickets/{readable}"), work, b"");
        assert_eq!(reply.status, 200, "{readable}");
    }

    // A comment lands on the ticket it names, or on the token's own, written by the session.
    let comment = json!({ "text": "Started; see igcw_0123abcd" }).to_string();
    let posted = hubs.cloud("POST", "/comments", work, comment.as_bytes());
    assert_eq!(posted.status, 200, "{}", posted.text());
    assert_eq!(posted.json()["results"][0]["id"], id.as_str());
    let read = |ticket: &str| {
        hubs.cloud("GET", &format!("/tickets/{ticket}"), work, b"")
            .json()
    };
    assert_eq!(read(&id)["comments"][0]["author"], SESSION);
    assert_eq!(
        read(&id)["comments"][0]["text"],
        "Started; see igcw_[redacted]"
    );
    let comment = json!({ "id": other, "text": "Seen here too" }).to_string();
    let posted = hubs.cloud("POST", "/comments", work, comment.as_bytes());
    assert_eq!(posted.status, 200, "{}", posted.text());
    assert_eq!(read(&other)["comments"][0]["text"], "Seen here too");

    // A tell to a CLI worker's ticket marks the comment for its daemon, as a private tell does.
    let holder = "cli-claude-0a1b2c3d";
    hubs.db()
        .execute(
            "UPDATE tickets SET status = 'in_progress', assignee = ?1, session = ?1
             WHERE id = ?2",
            [holder, sibling.as_str()],
        )
        .unwrap();
    let tell = json!({ "args": ["--now", sibling, "Rebase on mine"] }).to_string();
    let told = hubs.cloud("POST", "/tells", work, tell.as_bytes());
    assert_eq!(told.status, 200, "{}", told.text());
    assert_eq!(told.json()["refused"], false, "{}", told.text());
    let detail = read(&sibling);
    let said = &detail["comments"][0];
    assert_eq!(said["text"], format!("from {SESSION}: Rebase on mine"));
    assert_eq!(detail["metadata"]["tell"], said["n"]);
    assert_eq!(detail["metadata"]["tell_now"], said["n"]);
    let usage = json!({ "args": ["only one word"] }).to_string();
    let refused = hubs.cloud("POST", "/tells", work, usage.as_bytes()).json();
    assert_eq!(refused["refused"], true, "{refused}");

    // A ticket filed through the cloud is filed as through the private batch route.
    let filed = json!({"ops": [{"op": "create", "fields": {"title": "A bug I found"}}]});
    let created = hubs.cloud("POST", "/tickets", work, filed.to_string().as_bytes());
    assert_eq!(created.status, 200, "{}", created.text());
    let created = created.json();
    let new = created["results"][0]["id"].as_str().unwrap();
    assert_eq!(read(new)["title"], "A bug I found");
    // Neither route takes another kind of operation.
    let close = json!({"ops": [{"op": "close", "id": other, "reason": "x"}]}).to_string();
    for route in ["/comments", "/tickets"] {
        let refused = hubs.cloud("POST", route, work, close.as_bytes());
        assert_eq!(refused.status, 400, "{route}");
    }
}

#[test]
fn a_work_token_reads_attachments_and_saves_only_its_own_work() {
    let hubs = Hubs::start("saves");
    let epic = hubs.create("The epic", None);
    let id = hubs.create("Cloud work", Some(&epic));
    let sibling = hubs.create("Someone else's", Some(&epic));
    let other = hubs.create("Unrelated", None);
    let tokens = hubs.session(&id);
    let work = Some(tokens.work.as_str());

    // The attachments of the ticket and its ancestors.
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x02\0\0\0\x02\x08\x06\0\0\0\x01\x01\x01";
    let upload = send(
        hubs.private(),
        "POST",
        &format!("/pj/api/tickets/{epic}/attachments?name=plan.png"),
        Some(&hubs.machine_token),
        png,
    );
    assert_eq!(upload.status, 200, "{}", upload.text());
    let listed = hubs.cloud("GET", "/attachments", work, b"").json();
    assert_eq!(listed[0]["name"], "plan.png");
    let of_sibling = format!("/attachments/plan.png?ticket={sibling}");
    assert_eq!(hubs.cloud("GET", &of_sibling, work, b"").status, 200);
    let of_other = format!("/attachments?ticket={other}");
    assert_eq!(hubs.cloud("GET", &of_other, work, b"").json(), json!([]));
    let file = hubs.cloud("GET", "/attachments/plan.png", work, b"");
    assert_eq!((file.status, file.body.as_slice()), (200, png.as_slice()));
    assert_eq!(
        hubs.cloud("GET", "/attachments/none.png", work, b"").status,
        404
    );

    // The saved work, sent as a bundle, is pushed to the ticket's saved-work ref.
    let worker = hubs.dir.join("worker");
    git(&hubs.dir, &["clone", "--quiet", "remote.git", "worker"]);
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
            "../work.bundle",
            "origin/main..HEAD",
        ],
    );
    let bundle = std::fs::read(hubs.dir.join("work.bundle")).unwrap();
    let stored = hubs.cloud("PUT", "/bundle", work, &bundle);
    assert_eq!(stored.status, 200, "{}", stored.text());
    // The ref is the configured saved-work prefix, `ignite/` unless set, and the ticket.
    let saved = format!("ignite/{id}");
    assert_eq!(stored.json()["saved"], saved.as_str());
    let tip = git(&worker, &["rev-parse", "HEAD"]);
    assert_eq!(
        git(&hubs.dir.join("remote.git"), &["rev-parse", &saved]),
        tip
    );
    assert_eq!(hubs.cloud("PUT", "/bundle", work, b"junk").status, 422);

    // The work token reports nothing, and a machine token is no cloud token.
    let digest = json!({ "lines": [] }).to_string();
    assert_eq!(
        hubs.cloud("POST", "/digest", work, digest.as_bytes())
            .status,
        401
    );
    let machine = Some(hubs.machine_token.as_str());
    assert_eq!(
        hubs.cloud("GET", &format!("/tickets/{id}"), machine, b"")
            .status,
        401
    );
}

#[test]
fn a_report_token_can_only_report() {
    let hubs = Hubs::start("report");
    let id = hubs.create("Cloud work", None);
    let tokens = hubs.session(&id);
    let report = Some(tokens.report.as_str());
    let secret = tokens.work.clone();

    for (method, path) in [
        ("GET", format!("/tickets/{id}")),
        ("POST", "/comments".to_owned()),
        ("POST", "/tells".to_owned()),
        ("POST", "/tickets".to_owned()),
        ("GET", "/attachments".to_owned()),
        ("GET", "/attachments/plan.png".to_owned()),
        ("PUT", "/bundle".to_owned()),
    ] {
        assert_eq!(
            hubs.cloud(method, &path, report, b"{}").status,
            401,
            "{path}"
        );
    }

    let line = |index: u32, session: &str, text: &str| json!({"session": session, "turn": 1, "index": index, "kind": "assistant", "text": text});
    let digest = json!({
        "lines": [line(0, SESSION, "hello"), line(1, SESSION, &format!("token {secret}"))],
        "model": "claude-sonnet-5-5",
    });
    let posted = hubs.cloud("POST", "/digest", report, digest.to_string().as_bytes());
    assert_eq!(posted.status, 200, "{}", posted.text());
    assert_eq!(posted.json()["stored"], 2);
    let page = send(
        hubs.private(),
        "GET",
        &format!("/pj/api/transcripts/{SESSION}"),
        None,
        b"",
    );
    let page = page.text();
    assert!(page.contains("hello"), "{page}");
    assert!(page.contains(&format!("cloud-{SESSION}")), "{page}");
    assert!(
        !page.contains(&secret[5..]),
        "the token is redacted: {page}"
    );
    let foreign = json!({ "lines": [line(2, "cse_someoneelse0123456789", "x")] });
    let refused = hubs.cloud("POST", "/digest", report, foreign.to_string().as_bytes());
    assert_eq!(refused.status, 400);

    let request = |id: &str| {
        json!({"request": id, "model": "claude-sonnet-5-5", "at": now(),
               "input_tokens": 10, "output_tokens": 2})
    };
    let usage = json!({ "requests": [request("r1"), request("r2")] }).to_string();
    assert_eq!(
        hubs.cloud("POST", "/usage", report, usage.as_bytes())
            .json()["stored"],
        2
    );
    assert_eq!(
        hubs.cloud("POST", "/usage", report, usage.as_bytes())
            .json()["stored"],
        0
    );
    assert_eq!(
        cloud_tokens::ticket_usage(&hubs.db(), &id).unwrap(),
        [20, 4, 0, 0]
    );

    let transcript = format!("{{\"a\":1}}\n{{\"token\":\"{secret}\"}}\n");
    let stored = hubs.cloud("PUT", "/transcript", report, transcript.as_bytes());
    assert_eq!(stored.status, 200, "{}", stored.text());
    let file = hubs
        .dir
        .join("cloud-transcripts")
        .join(format!("{SESSION}.jsonl"));
    let kept = std::fs::read_to_string(file).unwrap();
    assert_eq!(kept, "{\"a\":1}\n{\"token\":\"igcw_[redacted]\"}\n");
    let again = hubs.cloud("PUT", "/transcript", report, transcript.as_bytes());
    assert_eq!(again.status, 409, "one transcript per token");
}

#[test]
fn expired_and_revoked_tokens_get_401() {
    let hubs = Hubs::start("revoked");
    let id = hubs.create("Cloud work", None);
    let tokens = hubs.session(&id);
    let work = Some(tokens.work.as_str());
    let report = Some(tokens.report.as_str());
    let ticket = format!("/tickets/{id}");
    assert_eq!(hubs.cloud("GET", &ticket, work, b"").status, 200);

    // Closing the ticket, as a landing does, revokes the work token at once; the report token
    // still sends the last digest.
    hubs.batch(&json!([{"op": "close", "id": id, "reason": "landed"}]));
    let refused = hubs.cloud("GET", &ticket, work, b"");
    assert_eq!(
        (refused.status, refused.body.as_slice()),
        (401, b"{}".as_slice())
    );
    let digest = json!({ "lines": [] }).to_string();
    assert_eq!(
        hubs.cloud("POST", "/digest", report, digest.as_bytes())
            .status,
        200
    );

    // A report token past its time is refused too.
    hubs.db()
        .execute(
            "UPDATE cloud_tokens SET expires_at = '2000-01-01T00:00:00.000Z' WHERE scope = 'report'",
            [],
        )
        .unwrap();
    assert_eq!(
        hubs.cloud("POST", "/digest", report, digest.as_bytes())
            .status,
        401
    );

    // A work token past its time, and one whose ticket is neither reserved nor assigned
    // any more, likewise.
    let next = hubs.create("Next", None);
    let tokens = hubs.session(&next);
    let path = format!("/tickets/{next}");
    hubs.db()
        .execute(
            "UPDATE cloud_tokens SET expires_at = '2000-01-01T00:00:00.000Z' WHERE scope = 'work'",
            [],
        )
        .unwrap();
    assert_eq!(
        hubs.cloud("GET", &path, Some(&tokens.work), b"").status,
        401
    );
    let last = hubs.create("Last", None);
    let tokens = hubs.session(&last);
    // The hub claimed the ticket for the session at its registration; release that claim.
    hubs.db()
        .execute(
            "UPDATE tickets SET status = 'open', assignee = NULL, machine = NULL WHERE id = ?1",
            [&last],
        )
        .unwrap();
    hubs.db().execute("DELETE FROM reservations", []).unwrap();
    cloud_tokens::revoke_unheld(&hubs.db(), now()).unwrap();
    let path = format!("/tickets/{last}");
    assert_eq!(
        hubs.cloud("GET", &path, Some(&tokens.work), b"").status,
        401
    );
}

#[test]
fn a_work_token_reads_the_result_cache_and_check_history_but_stores_nothing() {
    let hubs = Hubs::start("results");
    let id = hubs.create("Cloud work", None);
    let tokens = hubs.session(&id);
    let work = Some(tokens.work.as_str());

    // A fleet machine stores a pass on the private listener.
    let key = json!({ "check": "rust:a::b", "hash": "1".repeat(64), "platform": null });
    let stored = json!({ "results": [{
        "key": key, "outcome": "pass", "machine": "m-1", "record": 0, "output": null,
    }] })
    .to_string();
    let reply = send(
        hubs.private(),
        "POST",
        "/pj/api/results/store",
        Some(&hubs.machine_token),
        stored.as_bytes(),
    );
    assert_eq!(reply.status, 200, "{}", reply.text());

    // The session finds it, and nothing for inputs the fleet has not checked.
    let other = json!({ "check": "rust:a::b", "hash": "2".repeat(64), "platform": null });
    let lookup = json!({ "keys": [key, other] }).to_string();
    let found = hubs.cloud("POST", "/results/lookup", work, lookup.as_bytes());
    assert_eq!(found.status, 200, "{}", found.text());
    let results = found.json()["results"].clone();
    assert_eq!(results[0]["outcome"], "pass");
    assert_eq!(results[0]["machine"], "m-1");
    assert_eq!(results[1], Value::Null);
    assert_eq!(
        hubs.cloud("POST", "/results/lookup", None, lookup.as_bytes())
            .status,
        401
    );
    let report = Some(tokens.report.as_str());
    assert_eq!(
        hubs.cloud("POST", "/results/lookup", report, lookup.as_bytes())
            .status,
        401,
        "the report token only reports"
    );

    // The check history reads as on the private listener.
    let stats = hubs.cloud("GET", "/checks/stats?family=rust&area=", work, b"");
    assert_eq!(stats.status, 200, "{}", stats.text());
    let fixes = hubs.cloud("GET", "/checks/fix-outcomes?outcome=product", work, b"");
    assert_eq!(fixes.status, 200, "{}", fixes.text());
    assert!(fixes.json().is_array(), "{}", fixes.text());

    // The session cannot store a result: the cloud listener has no such route.
    let reply = hubs.cloud("POST", "/results/store", work, stored.as_bytes());
    assert_eq!(reply.status, 404);
}

#[test]
fn a_work_token_stores_records_only_as_its_own_session() {
    let hubs = Hubs::start("records");
    let id = hubs.create("Cloud work", None);
    let other = hubs.create("Someone else's", None);
    let tokens = hubs.session(&id);
    let work = Some(tokens.work.as_str());
    let record = |machine: &str, ticket: &str| {
        json!({
            "machine": machine, "ticket": ticket, "session": "cli-claude-0a1b2c3d", "tree": null,
            "verb": "build", "class": "land", "family": "rust-tests", "queued_s": 0.0,
            "wall_s": 610.0, "cpu_s": 2300.0, "instructions": null, "peak_mb": 900,
            "outcome": null, "commit": null, "ignite": "abc", "at": "2026-12-02T20:00:00.000Z",
        })
    };
    // The body names a fleet machine and another ticket; the hub stores the session's own.
    let batch = json!({ "records": [record("m-1", &other)] }).to_string();
    let reply = hubs.cloud("POST", "/records", work, batch.as_bytes());
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json()["ids"].as_array().map(Vec::len), Some(1));
    let stored: (String, String, String, f64) = hubs
        .db()
        .query_row(
            "SELECT machine, ticket, session, wall_s FROM records",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        stored,
        (
            format!("cloud-{SESSION}"),
            id.clone(),
            SESSION.to_owned(),
            610.0
        )
    );

    let many: Vec<Value> = (0..201).map(|_| record("m-1", &id)).collect();
    let batch = json!({ "records": many }).to_string();
    assert_eq!(
        hubs.cloud("POST", "/records", work, batch.as_bytes())
            .status,
        413
    );
    let report = Some(tokens.report.as_str());
    let batch = json!({ "records": [record("m-1", &id)] }).to_string();
    assert_eq!(
        hubs.cloud("POST", "/records", report, batch.as_bytes())
            .status,
        401
    );
}

#[test]
fn a_refused_request_is_answered_before_its_body_arrives() {
    let hubs = Hubs::start("refused-early");
    let address = hubs.cloud.as_ref().unwrap().address();
    // A stranger declares a large body and sends only its start. Had the relay waited for the
    // whole body before passing on the answer, it would hold the connection while the stranger
    // kept sending, and this read would hit its hang guard instead.
    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(60)))
        .unwrap();
    stream
        .write_all(
            b"PUT /cloud/v1/bundle HTTP/1.1\r\nHost: hub\r\nAuthorization: Bearer igcw_00\r\n\
              Content-Length: 1000000\r\n\r\nPACK",
        )
        .unwrap();
    let read_status = |stream: TcpStream| {
        use std::io::BufRead;
        std::io::BufReader::new(stream)
            .lines()
            .next()
            .expect("an HTTP status line")
            .unwrap()
    };
    let reply = read_status(stream);
    assert!(reply.starts_with("HTTP/1.1 401"), "{reply}");

    // A declared length over the exchange limit must be refused before the body is sent.
    // Reading the status line avoids making the test depend on how TCP closes with unread data.
    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(60)))
        .unwrap();
    stream
        .write_all(b"POST /cloud/v1/exchange HTTP/1.1\r\nHost: hub\r\nContent-Length: 8192\r\n\r\n")
        .unwrap();
    let reply = read_status(stream);
    assert!(reply.starts_with("HTTP/1.1 413"), "{reply}");
}

/// A landing of `ticket` by the session, as the session's daemon sends it.
fn cloud_landing(ticket: &str, session: &str) -> Vec<u8> {
    json!({
        "ticket": ticket, "machine": format!("cloud-{session}"), "session": session,
        "work": {"commits": ["3a9e4c1"], "files": ["src/a.rs"], "note": "Done"},
    })
    .to_string()
    .into_bytes()
}

#[test]
fn a_session_claims_and_lands_its_reserved_ticket() {
    let hubs = Hubs::start("claim");
    let id = hubs.create("Cloud work", None);
    let unreserved = hubs.create("Not the cloud's", None);
    let tokens = hubs.session(&id);
    let work = Some(tokens.work.as_str());
    let tree = br#"{"tree":"checkout"}"#;

    let claimed = hubs.cloud("POST", "/claim", work, tree);
    assert_eq!(claimed.status, 200, "{}", claimed.text());
    let brief = claimed.json();
    assert_eq!(brief["ticket"]["id"], id.as_str());
    assert_eq!(brief["ticket"]["assignee"], SESSION);
    assert_eq!(brief["ticket"]["machine"], format!("cloud-{SESSION}"));
    // A retry after a lost reply answers the same brief, though the reservation is gone.
    let again = hubs.cloud("POST", "/claim", work, tree);
    assert_eq!(again.status, 200, "{}", again.text());
    assert_eq!(hubs.cloud("POST", "/claim", work, b"{}").status, 400);

    // A landing names the token's own ticket, machine and session.
    let other = cloud_landing(&unreserved, SESSION);
    assert_eq!(hubs.cloud("POST", "/landed", work, &other).status, 400);
    let impostor = cloud_landing(&id, "cse_9999999999abcdefghijKLMN");
    assert_eq!(hubs.cloud("POST", "/landed", work, &impostor).status, 400);
    let landed = hubs.cloud("POST", "/landed", work, &cloud_landing(&id, SESSION));
    assert_eq!(landed.status, 200, "{}", landed.text());
    let ticket = send(
        hubs.private(),
        "GET",
        &format!("/pj/api/tickets/{id}"),
        Some(&hubs.machine_token),
        b"",
    )
    .json();
    assert_eq!(ticket["status"], "closed");
    // Closing the ticket ended the work token.
    assert_eq!(
        hubs.cloud("GET", &format!("/tickets/{id}"), work, b"")
            .status,
        401
    );
}

/// A native Codex Cloud thread, named by its UUID, is registered only on the code bound to it,
/// trades the code and claims its ticket as `cloud-<uuid>`; a Claude session is not registered
/// on a ticket reserved for Codex.
#[test]
fn a_codex_thread_registers_trades_its_code_and_claims_as_itself() {
    const THREAD: &str = "0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";
    let hubs = Hubs::start("codex");
    let id = hubs.create("Codex work", None);
    let code = hubs.mint(&id, 0.0);
    let conn = hubs.db();
    conn.execute(
        "UPDATE reservations SET provider = 'codex' WHERE ticket = ?1",
        [&id],
    )
    .unwrap();
    let ticket = TicketId::new(&id).unwrap();
    let thread = CloudSessionId::new(THREAD).unwrap();
    assert!(cloud_tokens::register_session(&conn, &ticket, &thread, now()).unwrap());
    let register = |session: &str| {
        let body = json!({"ticket": id, "session": session, "tier": "light",
                          "routine": "asenvcfg_saved", "started_at": now()});
        send(
            hubs.private(),
            "POST",
            "/pj/api/cloud/sessions",
            Some(&hubs.machine_token),
            body.to_string().as_bytes(),
        )
    };
    assert_eq!(register(SESSION).status, 409);
    let registered = register(THREAD);
    assert_eq!(registered.status, 200, "{}", registered.text());
    assert_eq!(registered.json()["session"], THREAD);

    let reply = hubs.exchange(&code);
    assert_eq!(reply.status, 200, "{}", reply.text());
    let reply = reply.json();
    assert_eq!(reply["session"], THREAD);
    assert_eq!(reply["machine"], format!("cloud-{THREAD}"));
    let work = reply["work_token"].as_str();
    let claimed = hubs.cloud("POST", "/claim", work, br#"{"tree":"checkout"}"#);
    assert_eq!(claimed.status, 200, "{}", claimed.text());
    assert_eq!(
        claimed.json()["ticket"]["machine"],
        format!("cloud-{THREAD}")
    );
}

#[test]
fn a_ticket_not_reserved_for_the_cloud_is_not_claimed() {
    let hubs = Hubs::start("unreserved");
    let id = hubs.create("Cloud work", None);
    hubs.mint(&id, 0.0);
    hubs.db()
        .execute(
            "UPDATE reservations SET machine = 'm-1' WHERE ticket = ?1",
            [&id],
        )
        .unwrap();
    assert_eq!(hubs.register(&id)["accepted"], false);
    let status: String = hubs
        .db()
        .query_row("SELECT status FROM tickets WHERE id = ?1", [&id], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(status, "open");
}

#[test]
fn a_release_records_the_ref_the_last_bundle_was_pushed_to() {
    let hubs = Hubs::start("release");
    let id = hubs.create("Cloud work", None);
    let tokens = hubs.session(&id);
    let work = Some(tokens.work.as_str());
    let claimed = hubs.cloud("POST", "/claim", work, br#"{"tree":"checkout"}"#);
    assert_eq!(claimed.status, 200, "{}", claimed.text());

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
    assert_eq!(hubs.cloud("PUT", "/bundle", work, &bundle).status, 200);

    let body = json!({ "reason": "Blocked on the rules", "needs": null }).to_string();
    let released = hubs.cloud("POST", "/release", work, body.as_bytes());
    assert_eq!(released.status, 200, "{}", released.text());
    let ticket = send(
        hubs.private(),
        "GET",
        &format!("/pj/api/tickets/{id}"),
        Some(&hubs.machine_token),
        b"",
    )
    .json();
    assert_eq!(ticket["status"], "open", "{ticket}");
    assert_eq!(ticket["metadata"]["saved_branch"], format!("ignite/{id}"));
    // Releasing ended the work token.
    assert_eq!(
        hubs.cloud("POST", "/release", work, body.as_bytes()).status,
        401
    );
}

#[test]
fn a_delegated_command_goes_from_the_session_to_a_machine_and_its_result_back() {
    use ignite_core::protocol::delegation::{DelegationFile, DelegationResult, decode, encode};
    let hubs = Hubs::start("delegation");
    let id = hubs.create("Cloud work", None);
    let tokens = hubs.session(&id);
    let ask = json!({ "names": ["video"] }).to_string();
    let next = |token: Option<&str>| {
        send(
            hubs.private(),
            "POST",
            "/pj/api/delegations/next",
            token,
            ask.as_bytes(),
        )
    };
    assert_eq!(next(Some(&hubs.machine_token)).json(), Value::Null);

    let request = json!({ "name": "video", "args": ["film", "abc", "1:00"] }).to_string();
    assert_eq!(
        hubs.cloud(
            "POST",
            "/delegations",
            Some(&tokens.report),
            request.as_bytes()
        )
        .status,
        401,
        "the report token may not ask"
    );
    let queued = hubs.cloud(
        "POST",
        "/delegations",
        Some(&tokens.work),
        request.as_bytes(),
    );
    assert_eq!(queued.status, 200, "{}", queued.text());
    let delegation = queued.json()["id"].as_str().unwrap().to_owned();
    let read = format!("/delegations/{delegation}");
    assert_eq!(
        hubs.cloud("GET", &read, Some(&tokens.work), b"").status,
        202
    );

    assert_eq!(next(None).status, 401, "a machine's token is needed");
    let job = next(Some(&hubs.machine_token)).json();
    assert_eq!(job["id"], delegation.as_str());
    assert_eq!(job["args"], json!(["film", "abc", "1:00"]));
    assert_eq!(job["ticket"], id.as_str());

    let result = DelegationResult {
        exit: Some(0),
        stdout: "/arena/abc/film/a.jpg\n".to_owned(),
        files: vec![DelegationFile {
            path: "abc/film/a.jpg".to_owned(),
            printed: "/arena/abc/film/a.jpg".to_owned(),
            bytes: 4,
        }],
        machine: "m-1".to_owned(),
        ..DelegationResult::default()
    };
    let body = encode(&result, &[b"jpeg".to_vec()]);
    let put = format!("/pj/api/delegations/{delegation}");
    let sent = send(
        hubs.private(),
        "PUT",
        &put,
        Some(&hubs.machine_token),
        &body,
    );
    assert_eq!(sent.status, 200, "{}", sent.text());

    let done = hubs.cloud("GET", &format!("{read}?wait=5"), Some(&tokens.work), b"");
    assert_eq!(done.status, 200, "{}", done.text());
    let (got, files) = decode(&done.body).unwrap();
    assert_eq!((got, files), (result, vec![&b"jpeg"[..]]));
    assert_eq!(
        hubs.cloud("GET", &read, Some(&tokens.work), b"").status,
        404,
        "a result is read once"
    );
    // The public way in serves none of the private routes.
    assert_eq!(
        hubs.cloud(
            "POST",
            "/delegations/next",
            Some(&tokens.work),
            ask.as_bytes()
        )
        .status,
        404
    );
}

fn ticket_comments(hubs: &Hubs, ticket: &str) -> Vec<String> {
    let db = hubs.db();
    let mut stmt = db
        .prepare("SELECT text FROM comments WHERE ticket = ?1 ORDER BY n")
        .unwrap();
    stmt.query_map([ticket], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn a_manual_launch_at_the_cap_waits_names_its_holder_and_comments_when_started() {
    let config = format!(
        "{CONFIG}\n[pool.cloud]\nlauncher = \"m1\"\nenvironment = \"env_test\"\n\
         repository = \"https://example.com/repository\"\nlistener = \"http://127.0.0.1:0\"\n\
         offers = []\nlaunch_tier = \"haiku\"\n"
    );
    let hubs = Hubs::start_with_config("cap-wait", &config);
    let m1_token = ignite_store::hub::tokens::issue(&hubs.db(), &"m1".parse().unwrap()).unwrap();
    let first = hubs.create("Holding the cap", None);
    let queued = hubs.create("Waiting behind the cap", None);

    // Start and claim a session on `first` so the 1-session cap is full.
    let tokens = hubs.session(&first);
    let claimed = hubs.cloud(
        "POST",
        "/claim",
        Some(&tokens.work),
        br#"{"tree":"checkout"}"#,
    );
    assert_eq!(claimed.status, 200, "{}", claimed.text());

    // Launch `queued` manually while at the cap.
    let launch_req = json!({ "ticket": queued }).to_string();
    let launched = send(
        hubs.private(),
        "POST",
        "/pj/api/fleet/cloud/launch",
        Some(&hubs.machine_token),
        launch_req.as_bytes(),
    );
    assert_eq!(launched.status, 200, "{}", launched.text());
    let launched_json = launched.json();
    assert_eq!(launched_json["waiting"]["position"], 1, "{launched_json}");
    assert_eq!(
        launched_json["waiting"]["holding"][0]["session"], SESSION,
        "{launched_json}"
    );

    // The ticket has a comment naming the session holding the cap and the queue position.
    let initial = ticket_comments(&hubs, &queued);
    assert_eq!(initial.len(), 1, "{initial:?}");
    assert!(initial[0].contains(SESSION), "{initial:?}");
    assert!(initial[0].contains("position 1"), "{initial:?}");

    // The fleet view shows `queued` in waiting launches.
    let fleet = send(
        hubs.private(),
        "GET",
        "/pj/api/fleet",
        Some(&hubs.machine_token),
        b"",
    )
    .json();
    assert_eq!(fleet["cloud"]["waiting"][0]["ticket"], queued.as_str());

    // While at the cap, `/next` does not hand out the waiting launch.
    let ask_body = json!({
        "machine": "m1",
        "os": "linux",
        "free_ticket_trees": 1,
        "free_cores": 4.0,
        "families": ["rust"],
        "cloud": true
    })
    .to_string();
    let refused = send(
        hubs.private(),
        "POST",
        "/pj/api/next",
        Some(&m1_token),
        ask_body.as_bytes(),
    );
    assert_eq!(refused.status, 200, "{}", refused.text());
    assert!(refused.json().get("ticket").is_none(), "{}", refused.text());

    // Close `first` so the cap opens up; `/next` now hands out `queued`, and launching it
    // posts a second comment on `queued` saying the session started.
    hubs.batch(&json!([{ "op": "close", "id": first, "reason": "done" }]));
    let next = send(
        hubs.private(),
        "POST",
        "/pj/api/next",
        Some(&m1_token),
        ask_body.as_bytes(),
    );
    assert_eq!(next.status, 200, "{}", next.text());
    let next_json = next.json();
    assert_eq!(next_json["ticket"], queued.as_str(), "{next_json}");
    let code = next_json["code"].as_str().unwrap();

    let start_req = json!({ "ticket": queued, "reservation": code }).to_string();
    let started = send(
        hubs.private(),
        "POST",
        "/pj/api/cloud/launches",
        Some(&m1_token),
        start_req.as_bytes(),
    );
    assert_eq!(started.status, 200, "{}", started.text());

    let after_start = ticket_comments(&hubs, &queued);
    assert_eq!(after_start.len(), 2, "{after_start:?}");
    assert!(after_start[1].contains("started"), "{after_start:?}");
}
