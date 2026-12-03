//! The listeners published on the public internet. The read-only listener serves reads and
//! refuses every write, including a machine's first registration, which needs no token on the
//! private listener. The cloud listener serves only the cloud workers' routes. A test lists the
//! private listener's routes and checks what each listener answers for every one.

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
        ("PUT", "/pj/api/artifacts/oracles-ab.tar.zst"),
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
        "/pj/api/artifacts",
    ] {
        assert_eq!(status(public.address(), "GET", path, ""), 404, "{path}");
        assert_eq!(status(public.address(), "HEAD", path, ""), 404, "{path}");
    }
    assert_eq!(status(private.address(), "GET", "/pj/api/tickets", ""), 200);
    // Build artifacts download from the public listener: a missing one is 404 from the route
    // itself, not the allowlist, since it names the artifact.
    let missing = reply(
        public.address(),
        "GET",
        "/pj/api/artifacts/oracles-ab.tar.zst",
        "",
    );
    assert!(
        missing.contains("no artifact oracles-ab.tar.zst"),
        "{missing}"
    );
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

/// Every API route of the private listener, by method and path under `/pj/api`. The test
/// checks that the private listener serves each one, so a route renamed or removed shows up
/// here, and that neither published listener serves any of them except the public feed.
const PRIVATE_ROUTES: &[(&str, &str)] = &[
    ("GET", "/tickets"),
    ("GET", "/tickets/T1"),
    ("GET", "/graph"),
    ("GET", "/leases"),
    ("POST", "/leases/x"),
    ("GET", "/export"),
    ("POST", "/batch"),
    ("POST", "/import"),
    ("POST", "/tickets/T1/attachments"),
    ("GET", "/tickets/T1/attachments/a.png"),
    ("GET", "/fleet"),
    ("PUT", "/fleet"),
    ("POST", "/machines/register"),
    ("POST", "/machines/heartbeat"),
    ("GET", "/machines/versions"),
    ("POST", "/next"),
    ("POST", "/claims"),
    ("POST", "/landed"),
    ("POST", "/release"),
    ("POST", "/close"),
    ("POST", "/records"),
    ("POST", "/metrics/import"),
    ("GET", "/efficiency/records"),
    ("GET", "/efficiency/metrics"),
    ("GET", "/efficiency/state"),
    ("POST", "/listings/lookup"),
    ("POST", "/verdicts/lookup"),
    ("GET", "/tips/rounds/last"),
    ("GET", "/rates"),
    ("GET", "/candidates?commit=abcd"),
    ("POST", "/candidates"),
    ("POST", "/candidates/size"),
    ("GET", "/checks/flaky"),
    ("POST", "/checks/state"),
    ("GET", "/commands/rejected"),
    ("POST", "/actions/runs"),
    ("POST", "/transcripts/append"),
    ("GET", "/transcripts/s1"),
    ("POST", "/cloud/sessions"),
    ("GET", "/cloud/routines/light"),
    ("PUT", "/cloud/routines/light"),
    ("POST", "/cloud/launches"),
    ("POST", "/cloud/sessions/release"),
];

/// Whether a reply is the refusal of a route nobody serves, rather than a served route's
/// answer such as "Ticket T1 not found".
fn unknown_route(reply: &str) -> bool {
    reply.contains("Unknown route") || reply.contains("no route")
}

#[test]
fn each_listener_serves_its_own_routes_and_nothing_else() {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-listeners-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let server = HubServer {
        config: Config::parse("ignite.toml", CONFIG).unwrap(),
        listen: "127.0.0.1:0".to_owned(),
        database: dir.join("hub.sqlite"),
        wordmark: None,
    };
    let private = server.start().unwrap();
    let public = server.start_read_only().unwrap();
    let cloud = server.start_as(Listener::Cloud).unwrap();

    for &(method, route) in PRIVATE_ROUTES {
        let path = format!("/pj/api{route}");
        let answer = reply(private.address(), method, &path, "{}");
        assert!(
            !unknown_route(&answer),
            "the private listener serves {method} {path}"
        );
        let refusal = status(public.address(), method, &path, "{}");
        assert!(
            matches!(refusal, 404 | 405),
            "public {method} {path}: {refusal}"
        );
        assert_eq!(
            status(cloud.address(), method, &path, "{}"),
            404,
            "cloud {method} {path}"
        );
        // Nor under the cloud prefix.
        let prefixed = format!("/cloud/v1{route}");
        if ignite_hub::routes::cloud::route_of(method, &prefixed).is_none() {
            assert_eq!(
                status(cloud.address(), method, &prefixed, "{}"),
                404,
                "{prefixed}"
            );
        }
    }
    // The public listener's own API route and pages; the pages with private data are not.
    assert_eq!(
        status(public.address(), "GET", "/pj/api/feed?since=0", ""),
        200
    );
    assert_eq!(status(public.address(), "GET", "/", ""), 200);
    for path in [
        "/pool/session/s1",
        &format!("/attachments/{}", "a".repeat(64)),
    ] {
        assert_eq!(status(public.address(), "GET", path, ""), 404, "{path}");
    }

    // The cloud listener serves its allowlist and nothing else: no page, no asset, and every
    // listed route refuses a request without a valid token or code, saying nothing.
    for (method, path) in [
        ("GET", "/"),
        ("HEAD", "/"),
        ("GET", "/pj/"),
        ("GET", "/pool"),
        ("GET", "/pool/session/s1"),
        ("GET", "/api/feed?since=0"),
        ("GET", "/cloud/v1"),
        ("GET", "/cloud/v1/tickets"),
        ("POST", "/cloud/v1/tickets/T1"),
        ("GET", "/cloud/v1/exchange"),
        ("DELETE", "/cloud/v1/bundle"),
        ("GET", "/cloud/v1/claim"),
        ("PUT", "/cloud/v1/landed"),
        ("GET", "/cloud/v1/release"),
        ("POST", "/cloud/v1/claim/T1"),
        ("GET", "/cloud/v1/attachments/a/b"),
        ("GET", "/pj/api/artifacts/oracles-ab.tar.zst"),
        ("PUT", "/pj/api/artifacts/oracles-ab.tar.zst"),
    ] {
        assert_eq!(
            status(cloud.address(), method, path, "{}"),
            404,
            "{method} {path}"
        );
    }
    for route in ignite_core::protocol::cloud::CLOUD_ROUTES {
        let path = format!("/cloud/v1{}", route.path)
            .replace("{id}", "T1")
            .replace("{name}", "a.png");
        let body = if route.scope.is_none() {
            r#"{"code":"igcc_00"}"#
        } else {
            "{}"
        };
        let answer = reply(cloud.address(), route.method, &path, body);
        assert_eq!(
            answer.split(' ').nth(1),
            Some("401"),
            "{} {path}: {answer}",
            route.method
        );
        assert!(answer.ends_with("\r\n\r\n{}"), "{answer}");
    }

    private.stop();
    public.stop();
    cloud.stop();
    let _ = std::fs::remove_dir_all(dir);
}
