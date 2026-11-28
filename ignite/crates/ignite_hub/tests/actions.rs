//! The dashboard's action buttons: a Tailscale user presses one on the private listener, the
//! named machine's heartbeat reply carries the run, the machine reports its steps, and the
//! settings menu reads them back. The public listener shows and accepts none of it.
#![allow(clippy::format_collect)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};

use serde_json::{Value, json};

use ignite_core::actions::ActionsView;
use ignite_core::config::{Config, Os};
use ignite_core::protocol::hub::MachineRegister;
use ignite_core::time::Timestamp;
use ignite_hub::server::HubServer;
use ignite_store::hub;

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

[machine.m2]
os = "macos"

[actions]
heading = "Install"

[[actions.run]]
id = "ipad"
label = "iPad"
machine = "m1"
command = ["make", "ipad"]
steps = ["Building", "Installing"]
"#;

const BROWSER: &[(&str, &str)] = &[
    ("Tailscale-User-Login", "someone@example.com"),
    ("X-Ignite-Dashboard", "1"),
];

fn send(
    address: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, String) {
    let extra: String = headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    let message = format!(
        "{method} {path} HTTP/1.0\r\nHost: hub\r\nConnection: close\r\n{extra}\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(address).unwrap();
    stream.write_all(message.as_bytes()).unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    let status = reply.split(' ').nth(1).unwrap().parse().unwrap();
    let body = reply
        .split_once("\r\n\r\n")
        .map_or("", |(_, body)| body)
        .to_owned();
    (status, body)
}

fn register(conn: &rusqlite::Connection, name: &str) -> String {
    // A machine's ID differs from its name in `ignite.toml`, which actions use.
    let machine = format!("id-{name}").parse().unwrap();
    let token = hub::tokens::issue(conn, &machine).unwrap();
    hub::fleet::register(
        conn,
        &MachineRegister {
            machine,
            name: name.to_owned(),
            os: Os::Macos,
            cores: 8,
            memory_mb: 8_192,
            families: Vec::new(),
            version: "first".to_owned(),
        },
        Timestamp::EPOCH,
    )
    .unwrap();
    format!("Bearer {token}")
}

/// A hub with `CONFIG` on a private and a public listener, and machines m1 and m2.
struct Rig {
    private: ignite_hub::server::RunningHub,
    public: ignite_hub::server::RunningHub,
    m1: String,
    m2: String,
}

impl Rig {
    fn new(name: &str) -> Rig {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-actions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let server = HubServer {
            config: Config::parse("ignite.toml", CONFIG).unwrap(),
            listen: "127.0.0.1:0".to_owned(),
            database: dir.join("hub.sqlite"),
            wordmark: None,
        };
        let conn = hub::open(&server.database).unwrap();
        let (m1, m2) = (register(&conn, "m1"), register(&conn, "m2"));
        drop(conn);
        Rig {
            private: server.start().unwrap(),
            public: server.start_read_only().unwrap(),
            m1,
            m2,
        }
    }

    /// A press of `action` on the private listener, or the public one, with `headers`.
    fn press(&self, public: bool, headers: &[(&str, &str)], action: &str) -> (u16, String) {
        let listener = if public { &self.public } else { &self.private };
        let body = json!({ "action": action }).to_string();
        send(
            listener.address(),
            "POST",
            "/api/actions/runs",
            headers,
            &body,
        )
    }

    /// What the settings menu reads.
    fn view(&self) -> ActionsView {
        let (status, body) = send(self.private.address(), "GET", "/api/actions", &[], "");
        assert_eq!(status, 200, "{body}");
        serde_json::from_str(&body).unwrap()
    }

    /// The runs a heartbeat's reply hands machine `name`.
    fn beat(&self, name: &str) -> Value {
        let token = if name == "m1" { &self.m1 } else { &self.m2 };
        let headers = [("Authorization", token.as_str()), ("X-Actor", "daemon")];
        let body = json!({"machine": format!("id-{name}"), "version": "first", "workers": []});
        let path = "/pj/api/machines/heartbeat";
        let (status, reply) = send(
            self.private.address(),
            "POST",
            path,
            &headers,
            &body.to_string(),
        );
        assert_eq!(status, 200, "{reply}");
        serde_json::from_str::<Value>(&reply).unwrap()["actions"].clone()
    }

    /// Machine `name`'s report on a run.
    fn report(&self, name: &str, body: &Value) -> u16 {
        let token = if name == "m1" { &self.m1 } else { &self.m2 };
        let headers = [("Authorization", token.as_str()), ("X-Actor", "daemon")];
        let path = "/pj/api/actions/progress";
        send(
            self.private.address(),
            "POST",
            path,
            &headers,
            &body.to_string(),
        )
        .0
    }
}

#[test]
fn only_a_tailscale_user_on_the_private_listener_presses_a_button() {
    let rig = Rig::new("press");
    // The settings menu reads the buttons at the root's `api/actions`; the public listener
    // has none to show.
    let view = rig.view();
    assert_eq!(view.heading, "Install");
    assert_eq!(view.buttons[0].label, "iPad");
    assert!(view.buttons[0].latest.is_none());
    assert_eq!(
        send(rig.public.address(), "GET", "/api/actions", &[], "").0,
        404
    );

    assert_eq!(rig.press(true, BROWSER, "ipad").0, 405);
    for headers in [&BROWSER[..1], &BROWSER[1..]] {
        assert_eq!(rig.press(false, headers, "ipad").0, 401);
    }
    assert_eq!(rig.press(false, BROWSER, "toaster").0, 404);
    let (status, body) = rig.press(false, BROWSER, "ipad");
    assert_eq!(status, 202, "{body}");
    let run: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(run["requested_by"], "someone");
    // A second press while the machine is busy names the run in progress.
    let (status, body) = rig.press(false, BROWSER, "ipad");
    assert_eq!(status, 409);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["run"]["id"],
        run["id"]
    );
}

#[test]
fn a_pressed_button_reaches_its_machine_and_its_steps_reach_the_menu() {
    let rig = Rig::new("run");
    let (_, body) = rig.press(false, BROWSER, "ipad");
    let id = serde_json::from_str::<Value>(&body).unwrap()["id"]
        .as_i64()
        .unwrap();

    // Only the named machine's heartbeat reply carries the run, and only once.
    assert_eq!(rig.beat("m2"), Value::Null);
    assert_eq!(rig.beat("m1"), json!([{"run": id, "action": "ipad"}]));
    assert_eq!(rig.beat("m1"), Value::Null);

    assert_eq!(
        rig.report("m2", &json!({"run": id, "state": "running"})),
        403
    );
    let building = json!({"run": id, "state": "running", "step": "Building"});
    assert_eq!(rig.report("m1", &building), 200);
    let latest = rig.view().buttons[0].latest.clone().unwrap();
    assert_eq!(latest.steps[0].name, "Building");
    assert!(latest.steps[0].ended_at.is_none());

    let done = json!({"run": id, "state": "succeeded", "log": "installed\n"});
    assert_eq!(rig.report("m1", &done), 200);
    assert_eq!(rig.view().buttons[0].estimate.len(), 1);
    let log_path = format!("/api/actions/runs/{id}/log");
    let log = send(rig.private.address(), "GET", &log_path, &[], "");
    assert_eq!(log, (200, "installed\n".to_owned()));
    assert_eq!(send(rig.public.address(), "GET", &log_path, &[], "").0, 404);
    // The machine is free again.
    assert_eq!(rig.press(false, BROWSER, "ipad").0, 202);
}
