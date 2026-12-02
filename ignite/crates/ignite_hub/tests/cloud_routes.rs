//! The cloud listener's routes against real listeners: a session trades its one-time code for
//! a work and a report token, the work token reads and writes only its own ticket (reading its
//! ancestors too), the report token only reports, and an expired or revoked token gets 401.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use ignite_core::config::Config;
use ignite_core::ids::TicketId;
use ignite_core::time::{SystemClock, Timestamp};
use ignite_core::traits::Clock;
use ignite_hub::server::{HubServer, RunningHub};
use ignite_store::hub::{self, cloud_tokens};

const CONFIG: &str = r#"
[repository]
remote = "origin"
staging = "staging"
master = "master"
trees = "trees"
checks = "checks"

[hub]
url = "http://127.0.0.1:0"
project = "pj"

[gate]
threshold = 0.004
cap = 400

[machine.m1]
os = "macos"
ticket_trees = 1
landing_trees = 1
trees_disk_gb = 10
floor = { batch = 1, tip = 1 }
"#;

fn now() -> Timestamp {
    SystemClock.now()
}

const SESSION: &str = "cse_0123456789abcdefghijKLMN";

struct Reply {
    status: u16,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

fn send(address: SocketAddr, method: &str, path: &str, token: Option<&str>, body: &[u8]) -> Reply {
    let auth = token.map_or_else(String::new, |token| {
        format!("Authorization: Bearer {token}\r\nX-Actor: tester\r\n")
    });
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: hub\r\nConnection: close\r\n{auth}Content-Length: {}\r\n\r\n",
        body.len()
    );
    let mut stream = TcpStream::connect(address).unwrap();
    // A hang fails the test instead of holding it forever.
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(60)))
        .unwrap();
    stream.write_all(head.as_bytes()).unwrap();
    let _ = stream.write_all(body);
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).unwrap();
    let split = reply
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a reply head");
    let head = String::from_utf8_lossy(&reply[..split]).into_owned();
    Reply {
        status: head.split(' ').nth(1).unwrap().parse().unwrap(),
        body: reply[split + 4..].to_vec(),
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// The tokens of one cloud session.
struct Tokens {
    work: String,
    report: String,
}

struct Hubs {
    dir: PathBuf,
    machine_token: String,
    private: Option<RunningHub>,
    cloud: Option<RunningHub>,
}

impl Drop for Hubs {
    fn drop(&mut self) {
        self.private.take().unwrap().stop();
        self.cloud.take().unwrap().stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Hubs {
    /// A private and a cloud listener over one database, the cloud one pushing bundles from a
    /// clone of a bare remote in `remote.git`.
    fn start(name: &str) -> Hubs {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("hub-cloud-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("remote.git")).unwrap();
        git(
            &dir.join("remote.git"),
            &["init", "--quiet", "--bare", "-b", "main"],
        );
        git(&dir, &["clone", "--quiet", "remote.git", "checkout"]);
        let checkout = dir.join("checkout");
        git(
            &checkout,
            &["commit", "--quiet", "--allow-empty", "-m", "first"],
        );
        git(&checkout, &["push", "--quiet", "origin", "main"]);
        let conn = hub::open(&dir.join("hub.sqlite")).unwrap();
        let machine_token = hub::tokens::issue(&conn, &"m-1".parse().unwrap()).unwrap();
        let server = HubServer {
            config: Config::parse("ignite.toml", CONFIG).unwrap(),
            listen: "127.0.0.1:0".to_owned(),
            database: dir.join("hub.sqlite"),
            wordmark: None,
        };
        Hubs {
            private: Some(server.start().unwrap()),
            cloud: Some(server.start_cloud(checkout).unwrap()),
            dir,
            machine_token,
        }
    }

    fn private(&self) -> SocketAddr {
        self.private.as_ref().unwrap().address()
    }

    fn cloud(&self, method: &str, path: &str, token: Option<&str>, body: &[u8]) -> Reply {
        let address = self.cloud.as_ref().unwrap().address();
        send(address, method, &format!("/cloud/v1{path}"), token, body)
    }

    fn db(&self) -> rusqlite::Connection {
        hub::open(&self.dir.join("hub.sqlite")).unwrap()
    }

    fn batch(&self, ops: &Value) -> Value {
        let body = json!({ "ops": ops }).to_string();
        let reply = send(
            self.private(),
            "POST",
            "/pj/api/batch",
            Some(&self.machine_token),
            body.as_bytes(),
        );
        assert_eq!(reply.status, 200, "{}", reply.text());
        reply.json()
    }

    fn create(&self, title: &str, parent: Option<&str>) -> String {
        let reply =
            self.batch(&json!([{"op": "create", "fields": {"title": title}, "parent": parent}]));
        reply["results"][0]["id"].as_str().unwrap().to_owned()
    }

    /// Reserves `ticket` for the cloud and mints its code, as dispatch does, minted `age`
    /// seconds ago.
    fn mint(&self, ticket: &str, age: f64) -> String {
        let conn = self.db();
        conn.execute(
            "INSERT OR REPLACE INTO reservations (ticket, machine, session, expires_at)
             VALUES (?1, 'cloud', 'launcher', '2999-01-01T00:00:00Z')",
            [ticket],
        )
        .unwrap();
        let now = now().plus_seconds(-age);
        cloud_tokens::mint_code(&conn, &TicketId::new(ticket).unwrap(), now)
            .unwrap()
            .code
    }

    /// The launcher's registration of the session it started for `ticket`.
    fn register(&self, ticket: &str) -> Value {
        let body = json!({
            "ticket": ticket, "session": SESSION, "tier": "light", "routine": "trig_1",
            "started_at": now(),
        });
        let reply = send(
            self.private(),
            "POST",
            "/pj/api/cloud/sessions",
            Some(&self.machine_token),
            body.to_string().as_bytes(),
        );
        assert_eq!(reply.status, 200, "{}", reply.text());
        reply.json()
    }

    fn exchange(&self, code: &str) -> Reply {
        self.exchange_body(json!({ "code": code }).to_string().as_bytes())
    }

    fn exchange_body(&self, body: &[u8]) -> Reply {
        self.cloud("POST", "/exchange", None, body)
    }

    /// A session at work on `ticket`, its code traded.
    fn session(&self, ticket: &str) -> Tokens {
        let code = self.mint(ticket, 0.0);
        assert_eq!(self.register(ticket)["accepted"], true);
        let reply = self.exchange(&code);
        assert_eq!(reply.status, 200, "{}", reply.text());
        let reply = reply.json();
        assert_eq!(reply["ticket"], ticket);
        assert_eq!(reply["machine"], format!("cloud-{SESSION}"));
        Tokens {
            work: reply["work_token"].as_str().unwrap().to_owned(),
            report: reply["report_token"].as_str().unwrap().to_owned(),
        }
    }
}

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
fn a_work_token_acts_only_on_its_ticket() {
    let hubs = Hubs::start("work");
    let epic = hubs.create("The epic", None);
    let id = hubs.create("Cloud work", Some(&epic));
    let sibling = hubs.create("Someone else's", Some(&epic));
    let other = hubs.create("Unrelated", None);
    let tokens = hubs.session(&id);
    let work = Some(tokens.work.as_str());

    assert_eq!(
        hubs.cloud("GET", &format!("/tickets/{id}"), work, b"")
            .status,
        200
    );
    let read = hubs.cloud("GET", &format!("/tickets/{epic}"), work, b"");
    assert_eq!(read.status, 200, "an ancestor is readable");
    assert_eq!(read.json()["title"], "The epic");
    for refused in [&sibling, &other] {
        let reply = hubs.cloud("GET", &format!("/tickets/{refused}"), work, b"");
        assert_eq!(reply.status, 404, "{refused}");
    }

    // A comment lands on the token's own ticket, written by the session.
    let comment = json!({ "text": "Started; see igcw_0123abcd" }).to_string();
    let posted = hubs.cloud("POST", "/comments", work, comment.as_bytes());
    assert_eq!(posted.status, 200, "{}", posted.text());
    assert_eq!(posted.json()["ticket"], id.as_str());
    assert_eq!(posted.json()["author"], SESSION);
    assert_eq!(posted.json()["text"], "Started; see igcw_[redacted]");
    // A body shaped like a batch is not a comment.
    let batch = json!({"ops": [{"op": "close", "id": other, "reason": "x"}]}).to_string();
    assert_eq!(
        hubs.cloud("POST", "/comments", work, batch.as_bytes())
            .status,
        400
    );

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
        ("GET", "/attachments".to_owned()),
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
    hubs.db().execute("DELETE FROM reservations", []).unwrap();
    cloud_tokens::revoke_unheld(&hubs.db(), now()).unwrap();
    let path = format!("/tickets/{last}");
    assert_eq!(
        hubs.cloud("GET", &path, Some(&tokens.work), b"").status,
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
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).unwrap();
    let reply = String::from_utf8_lossy(&reply);
    assert!(reply.starts_with("HTTP/1.1 401"), "{reply}");
    // The exchange, which takes no token, reads no more than a code needs.
    let padded = format!("{{\"code\":\"igcc_00\",\"pad\":\"{}\"}}", " ".repeat(8192));
    assert_eq!(hubs.exchange_body(padded.as_bytes()).status, 413);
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

#[test]
fn a_ticket_not_reserved_for_the_cloud_is_not_claimed() {
    let hubs = Hubs::start("unreserved");
    let id = hubs.create("Cloud work", None);
    let tokens = hubs.session(&id);
    hubs.db()
        .execute(
            "UPDATE reservations SET machine = 'm-1' WHERE ticket = ?1",
            [&id],
        )
        .unwrap();
    let reply = hubs.cloud("POST", "/claim", Some(&tokens.work), br#"{"tree":"t"}"#);
    assert_eq!(reply.status, 409, "{}", reply.text());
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
