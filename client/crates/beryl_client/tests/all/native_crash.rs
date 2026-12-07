//! Native crashes on desktop: the built app, started with `--crash-test`, starts its
//! monitor, faults, and leaves one minidump in the spool with the build's commit, the platform
//! and the install id; the uploader then posts it to the stub's minidump endpoint as a form.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use app_client::settings::Settings;
use beryl_telemetry::constants::platform;
use beryl_telemetry::{Caps, Consent, Item, Kind, Spool, Telemetry, Urls};

/// How long a test waits for the uploader.
const PATIENCE: Duration = Duration::from_secs(20);

/// One request the stub received: its path, its headers in lowercase and its body.
struct Request {
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

/// A server that answers one request with 200 and reports it.
fn stub() -> (String, mpsc::Receiver<Request>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let path = line
            .split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned();
        let mut headers = Vec::new();
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).unwrap();
            let Some((name, value)) = header.trim().split_once(':') else {
                break;
            };
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
        let length = headers
            .iter()
            .find(|(name, _)| name == "content-length")
            .map_or(0, |(_, value)| value.parse().unwrap());
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
        let _ = tx.send(Request {
            path,
            headers,
            body,
        });
    });
    (origin, rx)
}

/// The data folder of an app whose home folder is `home`.
fn data_of(home: &Path) -> PathBuf {
    if cfg!(windows) {
        home.join("ca.thurn.beryl")
    } else if cfg!(target_os = "linux") {
        home.join(".local").join("share").join("ca.thurn.beryl")
    } else {
        home.join("Library")
            .join("Application Support")
            .join("ca.thurn.beryl")
    }
}

/// Runs the app with `--crash-test fault` over a fresh home folder whose settings have crash
/// reports on, waits for it to end, and gives its data folder and its spool's one item.
fn crash(home: &Path, fault: &str, dsn: &str) -> Item {
    let data = data_of(home);
    let settings = Settings {
        analytics_answered: true,
        collect_crash_reports: true,
        ..Settings::default()
    };
    beryl_client::settings::save(&data, settings, &beryl_client::settings::Unknown::new()).unwrap();
    let built = Path::new(env!("CARGO_BIN_EXE_beryl"));
    #[cfg(not(windows))]
    let mut command = Command::new(built);
    #[cfg(windows)]
    let mut command = {
        // The app must be able to start its own monitor from an installation path with spaces.
        let executable = home.join("Beryl Crash Test.exe");
        if std::fs::hard_link(built, &executable).is_err() {
            std::fs::copy(built, &executable).unwrap();
        }
        let sockets = home.join("Socket Folder");
        std::fs::create_dir(&sockets).unwrap();
        let mut command = Command::new(executable);
        command
            .env("APPDATA", home)
            .env("LOCALAPPDATA", home)
            .env("TMP", &sockets)
            .env("TEMP", &sockets);
        command
    };
    let output = command
        .args(["--crash-test", fault])
        .env("HOME", home)
        .env_remove("XDG_DATA_HOME")
        .env("BERYL_SENTRY_DSN", dsn)
        .env_remove("BERYL_PROFILE")
        .env("BERYL_BUGS", home.join("bugs"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "{fault}: the app did not crash: {stderr}"
    );
    let spool = Spool::new(&data, Caps::default());
    let entries = spool.entries();
    assert_eq!(entries.len(), 1, "{fault}: one item in the spool: {stderr}");
    assert_eq!(entries[0].kind, Kind::Minidump, "{fault}");
    spool.read(&entries[0]).unwrap()
}

#[test]
fn a_fault_leaves_one_minidump_that_the_uploader_posts_as_a_form() {
    let home = tempfile::tempdir().unwrap();
    let (origin, requests) = stub();
    let dsn = format!("{}/1", origin.replacen("http://", "http://key@", 1));
    let item = crash(home.path(), "null", &dsn);
    assert!(item.body.starts_with(b"MDMP"), "a minidump's signature");
    assert_eq!(item.headers["commit"], env!("BERYL_COMMIT"));
    assert_eq!(item.headers["platform"], platform());
    let install = &item.headers["install"];
    assert_eq!(install.len(), 32, "an install id: {install}");

    let urls = Urls {
        sentry_dsn: dsn,
        ..Urls::none()
    };
    let telemetry = Telemetry::start(data_of(home.path()), Consent::YES, urls);
    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(request.path, "/api/1/minidump/?sentry_key=key");
    let content_type = request
        .headers
        .iter()
        .find(|(name, _)| name == "content-type")
        .map(|(_, value)| value.as_str())
        .unwrap_or_default();
    assert!(
        content_type.starts_with("multipart/form-data; boundary="),
        "{content_type}"
    );
    let body = String::from_utf8_lossy(&request.body);
    assert!(body.contains("name=\"upload_file_minidump\""), "{body}");
    assert!(
        body.contains(&format!(
            "name=\"sentry[tags][commit]\"\r\n\r\n{}\r\n",
            env!("BERYL_COMMIT")
        )),
        "{body}"
    );
    assert!(
        body.contains(&format!(
            "name=\"sentry[tags][install]\"\r\n\r\n{install}\r\n"
        )),
        "{body}"
    );
    let started = Instant::now();
    while !telemetry.spool_folder().entries().is_empty() {
        assert!(started.elapsed() < PATIENCE, "the sent minidump is deleted");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn an_abort_leaves_a_minidump() {
    assert_minidump("abort");
}

#[test]
fn a_stack_overflow_leaves_a_minidump() {
    #[cfg(windows)]
    if beryl_net::under_wine() {
        println!(
            "skipping a_stack_overflow_leaves_a_minidump: Wine does not reserve \
             SetThreadStackGuarantee space for a STATUS_STACK_OVERFLOW vectored exception handler"
        );
        return;
    }
    assert_minidump("stack-overflow");
}

fn assert_minidump(fault: &str) {
    let home = tempfile::tempdir().unwrap();
    // Nothing listens, so the item stays in the spool.
    let item = crash(home.path(), fault, "http://key@127.0.0.1:9/1");
    assert!(
        item.body.starts_with(b"MDMP"),
        "{fault}: a minidump's signature"
    );
}
