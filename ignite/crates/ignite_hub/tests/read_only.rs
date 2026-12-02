//! The listeners published on the public internet. The read-only listener serves reads and
//! refuses every write, including a machine's first registration, which needs no token on the
//! private listener. The cloud listener serves only the cloud workers' routes.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};

use ignite_core::config::Config;
use ignite_hub::server::{HubServer, Listener};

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

/// The status code of one request.
fn status(address: SocketAddr, method: &str, path: &str, body: &str) -> u16 {
    reply(address, method, path, body)
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

/// The whole reply to one request, status line, headers and body.
fn reply(address: SocketAddr, method: &str, path: &str, body: &str) -> String {
    let message = format!(
        "{method} {path} HTTP/1.0\r\nHost: hub\r\nConnection: close\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(address).unwrap();
    stream.write_all(message.as_bytes()).unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    reply
}

#[test]
fn the_public_listener_serves_reads_and_refuses_writes_and_export() {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-read-only-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let server = HubServer {
        config: Config::parse("ignite.toml", CONFIG).unwrap(),
        listen: "127.0.0.1:0".to_owned(),
        database: dir.join("hub.sqlite"),
        wordmark: None,
    };
    let public = server.start_read_only().unwrap();
    let private = server.start().unwrap();
    let register = r#"{"machine":"intruder"}"#;

    assert_eq!(status(public.address(), "HEAD", "/", ""), 200);
    assert_eq!(status(public.address(), "GET", "/", ""), 200);
    // The project's old page address redirects to the root.
    assert_eq!(status(public.address(), "GET", "/pj/", ""), 308);
    for (method, path) in [
        ("POST", "/pj/api/machines/register"),
        ("POST", "/pj/api/batch"),
        ("PUT", "/pj/api/tickets/x"),
        ("DELETE", "/pj/api/tickets/x"),
    ] {
        assert_eq!(status(public.address(), method, path, register), 405);
    }
    // Only the API routes the public dashboard's script fetches are served; every other one,
    // including those that only read, answers 404, so a new route is private by default.
    for path in [
        "/pj/api",
        "/pj/api/export",
        "/pj/api/export/x",
        "/pj/api/tickets",
        "/pj/api/fleet",
        "/pj/api/machines/versions",
        "/pj/api/checks/flaky",
    ] {
        assert_eq!(status(public.address(), "GET", path, ""), 404, "{path}");
        assert_eq!(status(public.address(), "HEAD", path, ""), 404, "{path}");
    }
    assert_eq!(status(private.address(), "GET", "/pj/api/tickets", ""), 200);
    // A long poll without a token is answered at once and empty, so strangers cannot hold the
    // request threads. Had it waited instead, this would still pass, but only after a minute.
    let feed = reply(public.address(), "GET", "/api/feed?since=0&wait=60", "");
    assert!(feed.ends_with(r#"{"changes":[],"seq":0}"#), "{feed}");
    // The private listener still serves the export and takes writes.
    assert_eq!(status(private.address(), "GET", "/pj/api/export", ""), 200);
    assert_ne!(
        status(
            private.address(),
            "POST",
            "/pj/api/machines/register",
            register
        ),
        405
    );

    public.stop();
    private.stop();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_cloud_listener_serves_only_the_cloud_routes() {
    let dir =
        ignite_core::test_files::temp_dir().join(format!("ignite-cloud-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let server = HubServer {
        config: Config::parse("ignite.toml", CONFIG).unwrap(),
        listen: "127.0.0.1:0".to_owned(),
        database: dir.join("hub.sqlite"),
        wordmark: None,
    };
    let cloud = server.start_as(Listener::Cloud).unwrap();
    // Every page, asset and API route of the other listeners, reads and writes alike.
    for (method, path) in [
        ("GET", "/"),
        ("HEAD", "/"),
        ("GET", "/pj/"),
        ("GET", "/pool"),
        ("GET", "/api/feed?since=0"),
        ("GET", "/pj/api/tickets"),
        ("GET", "/pj/api/export"),
        ("POST", "/pj/api/machines/register"),
        ("POST", "/pj/api/batch"),
        ("PUT", "/pj/api/fleet"),
        ("POST", "/pj/api/cloud/sessions"),
        ("GET", "/cloud/v1/tickets"),
        ("POST", "/cloud/v1/tickets/T1"),
    ] {
        assert_eq!(
            status(cloud.address(), method, path, "{}"),
            404,
            "{method} {path}"
        );
    }
    // The cloud routes answer, for now, that they are not written yet.
    assert_eq!(
        status(cloud.address(), "POST", "/cloud/v1/exchange", "{}"),
        501
    );
    assert_eq!(
        status(cloud.address(), "GET", "/cloud/v1/tickets/T1", ""),
        501
    );
    cloud.stop();
    let _ = std::fs::remove_dir_all(dir);
}
