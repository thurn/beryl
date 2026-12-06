//! The listeners, requests and sessions the cloud route tests share.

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

pub const CONFIG: &str = r#"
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

pub fn now() -> Timestamp {
    SystemClock.now()
}

pub const SESSION: &str = "cse_0123456789abcdefghijKLMN";

pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub fn send(
    address: SocketAddr,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: &[u8],
) -> Reply {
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

pub fn git(dir: &Path, args: &[&str]) -> String {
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
pub struct Tokens {
    pub work: String,
    pub report: String,
}

pub struct Hubs {
    pub dir: PathBuf,
    pub machine_token: String,
    pub private: Option<RunningHub>,
    pub cloud: Option<RunningHub>,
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
    pub fn start(name: &str) -> Hubs {
        Self::start_with_config(name, CONFIG)
    }

    /// Like [`Hubs::start`], with a custom `ignite.toml` configuration.
    pub fn start_with_config(name: &str, config_toml: &str) -> Hubs {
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
            config: Config::parse("ignite.toml", config_toml).unwrap(),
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

    pub fn private(&self) -> SocketAddr {
        self.private.as_ref().unwrap().address()
    }

    pub fn cloud(&self, method: &str, path: &str, token: Option<&str>, body: &[u8]) -> Reply {
        let address = self.cloud.as_ref().unwrap().address();
        send(address, method, &format!("/cloud/v1{path}"), token, body)
    }

    pub fn db(&self) -> rusqlite::Connection {
        hub::open(&self.dir.join("hub.sqlite")).unwrap()
    }

    pub fn batch(&self, ops: &Value) -> Value {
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

    pub fn create(&self, title: &str, parent: Option<&str>) -> String {
        let reply =
            self.batch(&json!([{"op": "create", "fields": {"title": title}, "parent": parent}]));
        reply["results"][0]["id"].as_str().unwrap().to_owned()
    }

    /// Reserves `ticket` for the cloud and mints its code, as dispatch does, minted `age`
    /// seconds ago.
    pub fn mint(&self, ticket: &str, age: f64) -> String {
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
    pub fn register(&self, ticket: &str) -> Value {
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

    pub fn exchange(&self, code: &str) -> Reply {
        self.exchange_body(json!({ "code": code }).to_string().as_bytes())
    }

    pub fn exchange_body(&self, body: &[u8]) -> Reply {
        self.cloud("POST", "/exchange", None, body)
    }

    /// A session at work on `ticket`, its code traded.
    pub fn session(&self, ticket: &str) -> Tokens {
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
