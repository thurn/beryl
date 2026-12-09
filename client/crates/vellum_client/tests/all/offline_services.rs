//! Every network client in `vellum_net::CLIENTS`, driven through its real connection code against a
//! loopback port that nothing listens on, must give up and report the failure instead of hanging.
//!
//! The headless tools app starts no table relay or updater and turns telemetry off, so a seeded
//! game cannot show what these clients do when their service is down. Each client is driven here
//! instead, at the entry point that owns its connection, with short limits.

use std::net::{Ipv4Addr, TcpListener};
use std::time::Duration;

use vellum_art::{ArtCache, ArtError, Origins};
use vellum_link_iroh::{Identity, IrohHost, RelayChoice};
use vellum_net::Limits;
use vellum_telemetry::{Consent, Headers, Kind, Options, Senders, Telemetry, Urls};
use vellum_update::fetch::{Http, Request, Ureq};

/// The limits each adapter gives its client: long enough that a refused connection is reported
/// as refused rather than timed out, short enough that a hang ends the test soon.
const TEST_LIMITS: Limits = Limits::new(5, 5, 10);

/// Drives one registered client against `port`, a loopback port that refuses connections, and
/// panics if the client does not report the failure.
type Adapter = fn(port: u16);

/// The adapter for each name in `vellum_net::CLIENTS`. A newly registered network client must add
/// its adapter here, at this test boundary, rather than make `vellum_net` depend on the client:
/// the registry stays a list of names and limits that every crate can import.
const ADAPTERS: &[(&str, Adapter)] = &[
    ("images", images),
    ("table-relay", table_relay),
    ("updates", updates),
    ("telemetry", telemetry),
];

#[test]
fn registered_services_report_connection_failure() {
    keep_requests_on_loopback();
    for client in vellum_net::CLIENTS {
        let Limits {
            connect,
            read,
            total,
        } = client.limits;
        for (what, limit) in [("connect", connect), ("read", read), ("total", total)] {
            assert!(
                limit > Duration::ZERO && limit < Duration::from_secs(60),
                "{}'s production {what} limit is {limit:?}",
                client.name
            );
        }
        let Some((_, adapter)) = ADAPTERS.iter().find(|(name, _)| *name == client.name) else {
            panic!(
                "the network client {:?} has no adapter in tests/all/offline_services.rs",
                client.name
            );
        };
        adapter(closed_port());
    }
}

/// Removes the proxy variables that `ureq` reads when it builds an agent, so that a request to a
/// loopback address goes to that address and not to a proxy elsewhere. The table relay's client
/// reads no proxy settings.
fn keep_requests_on_loopback() {
    for name in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        // SAFETY: nextest runs each test in a process of its own, and this runs before the test
        // starts any thread, so nothing else reads the environment while it changes.
        #[allow(unsafe_code)]
        unsafe {
            std::env::remove_var(name);
        }
    }
}

/// A loopback port that nothing listens on: bound once to find a free one, then released.
fn closed_port() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.local_addr().unwrap().port()
}

/// One card image fetched into an empty cache, with both image origins at the closed port.
fn images(port: u16) {
    let dir = tempfile::tempdir().unwrap();
    let origin = format!("http://127.0.0.1:{port}");
    let cache = ArtCache::with_limits(
        dir.path().to_owned(),
        Origins {
            cards: &origin,
            backs: &origin,
        },
        TEST_LIMITS,
    );
    let path = "/art_crop/front/0/a/0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d.jpg";
    let answer = cache.get(path);
    assert!(
        matches!(answer, Err(ArtError::Download(_))),
        "images: {answer:?}"
    );
}

/// A host opening its table at a custom relay on the closed port. The endpoint binds only on
/// loopback, so nothing but the relay address is dialled.
fn table_relay(port: u16) {
    let dir = tempfile::tempdir().unwrap();
    let identity = Identity::open(dir.path().join("host")).unwrap();
    let relay = RelayChoice::LoopbackUrl(format!("http://127.0.0.1:{port}"));
    let Err(error) = IrohHost::open_within(identity, relay, TEST_LIMITS) else {
        panic!("table-relay: the host opened without its relay");
    };
    assert_eq!(
        error.to_string(),
        "Vellum could not reach its relay.",
        "table-relay"
    );
}

/// The updater's manifest request to the closed port.
fn updates(port: u16) {
    let client = Ureq::within("0123456789abcdef0123456789abcdef01234567", TEST_LIMITS);
    let url = format!("https://127.0.0.1:{port}/manifest.json");
    let request = Request {
        url: &url,
        etag: None,
        from: 0,
    };
    let error = match client.get(&request) {
        Ok(response) => panic!("updates: answered {}", response.status),
        Err(error) => error,
    };
    assert_eq!(
        error.kind(),
        std::io::ErrorKind::ConnectionRefused,
        "updates: {error}"
    );
}

/// The uploader with an analytics batch, a Sentry envelope and a replay queued, each for a
/// destination at the closed port. Every attempt must choose to retry and keep its item.
fn telemetry(port: u16) {
    let data = tempfile::tempdir().unwrap();
    let origin = format!("http://127.0.0.1:{port}");
    let urls = Urls {
        posthog_host: origin.clone(),
        posthog_key: "phc_test".to_owned(),
        sentry_dsn: format!("http://key@127.0.0.1:{port}/1"),
        worker_base: origin,
    };
    let options = Options {
        senders: Senders::standard_within(TEST_LIMITS),
        ..Options::default()
    };
    let telemetry = Telemetry::start_with(data.path().to_owned(), Consent::YES, urls, options);
    let replay_headers = Headers::from([
        (
            "install".to_owned(),
            "0123456789abcdef0123456789abcdef".to_owned(),
        ),
        ("game".to_owned(), "1.2-3".to_owned()),
    ]);
    let queued = [
        (
            Kind::Analytics,
            Headers::new(),
            br#"[{"event":"e","distinct_id":"d"}]"#.to_vec(),
        ),
        (Kind::Envelope, Headers::new(), b"{}\n".to_vec()),
        (Kind::Replay, replay_headers, b"replay".to_vec()),
    ];
    for (kind, headers, body) in queued {
        assert!(
            telemetry.spool(kind, headers, body),
            "telemetry: {kind:?} was not queued"
        );
    }
    // The wait only ends a hang: a pass over three refused connections ends long before it.
    telemetry.flush(Duration::from_secs(60));
    let status = telemetry.status();
    for kind in [Kind::Analytics, Kind::Envelope, Kind::Replay] {
        assert!(
            status.waits[kind.index()].is_some(),
            "telemetry: {kind:?} did not choose to retry: {status:?}"
        );
    }
    assert_eq!(
        telemetry.spool_folder().entries().len(),
        3,
        "telemetry: the queued items were not all kept"
    );
}
