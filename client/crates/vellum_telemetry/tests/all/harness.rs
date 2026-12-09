//! A local HTTP server that answers each connection from a list and reports each request, a
//! fresh data folder per test, and a telemetry handle on a fake clock pointed at the server.

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use vellum_telemetry::{Consent, FakeClock, Options, Telemetry, Urls};

/// An install id and a build commit of the right shapes.
pub const INSTALL: &str = "0123456789abcdef0123456789abcdef";
pub const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// How long a test waits for something the uploader is expected to do.
pub const PATIENCE: Duration = Duration::from_secs(10);

/// One request the stub received.
#[derive(Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    /// Names in lowercase.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }
}

/// One answer the stub gives.
pub struct Answer {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: &'static str,
}

/// An answer with a status and a body.
pub fn answer(status: u16, body: &'static str) -> Answer {
    Answer {
        status,
        headers: Vec::new(),
        body,
    }
}

impl Answer {
    pub fn with(mut self, name: &'static str, value: &str) -> Self {
        self.headers.push((name, value.to_owned()));
        self
    }
}

/// An answer that never comes: the connection is held open.
pub fn hang() -> Answer {
    answer(0, "")
}

/// Starts a stub server answering each connection with the next of `answers`, and returns its
/// origin and the requests it receives. When the answers run out it stops listening, so a further
/// request fails to connect, unless an answer hangs, which keeps it listening.
pub fn stub(answers: Vec<Answer>) -> (String, mpsc::Receiver<Request>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut held: Vec<TcpStream> = Vec::new();
        for answer in answers {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let Some(request) = read(&stream) else {
                return;
            };
            let _ = tx.send(request);
            if answer.status == 0 {
                held.push(stream);
                continue;
            }
            let mut reply = format!("HTTP/1.1 {} X\r\n", answer.status);
            for (name, value) in &answer.headers {
                let _ = write!(reply, "{name}: {value}\r\n");
            }
            let _ = write!(
                reply,
                "Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                answer.body.len(),
                answer.body
            );
            let _ = stream.write_all(reply.as_bytes());
        }
        while !held.is_empty() {
            match listener.accept() {
                Ok((stream, _)) => held.push(stream),
                Err(_) => return,
            }
        }
    });
    (origin, rx)
}

fn read(stream: &TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_owned();
    let path = parts.next()?.to_owned();
    let mut headers = Vec::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        if header.trim().is_empty() {
            break;
        }
        let (name, value) = header.split_once(':')?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
    }
    let find = |name: &str| {
        headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
    };
    let mut body = Vec::new();
    if let Some(length) = find("content-length") {
        body.resize(length.parse().ok()?, 0);
        reader.read_exact(&mut body).ok()?;
    } else if find("transfer-encoding").is_some_and(|t| t.eq_ignore_ascii_case("chunked")) {
        loop {
            let mut size = String::new();
            reader.read_line(&mut size).ok()?;
            let size = usize::from_str_radix(size.trim(), 16).ok()?;
            let mut chunk = vec![0; size + 2];
            reader.read_exact(&mut chunk).ok()?;
            if size == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..size]);
        }
    }
    Some(Request {
        method,
        path,
        headers,
        body,
    })
}

/// Every destination at the stub's origin. Sentry's project is 1 and its key `key`.
pub fn urls(origin: &str) -> Urls {
    Urls {
        posthog_host: origin.to_owned(),
        posthog_key: "phc_test".to_owned(),
        sentry_dsn: format!("{}/1", origin.replacen("http://", "http://key@", 1)),
        worker_base: origin.to_owned(),
    }
}

/// A fresh data folder, removed when the guard drops.
pub struct DataDir(pub PathBuf);

impl Drop for DataDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn data_dir() -> DataDir {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("vellum-telemetry-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    DataDir(path)
}

/// Telemetry over `data`, sending to `origin`'s stub, on a fake clock the test moves.
pub fn start(data: &Path, consent: Consent, origin: &str) -> (Telemetry, Arc<FakeClock>) {
    let clock = Arc::new(FakeClock::default());
    let options = Options {
        clock: clock.clone(),
        ..Options::default()
    };
    let telemetry = Telemetry::start_with(data.to_owned(), consent, urls(origin), options);
    (telemetry, clock)
}

/// Waits for `done` to hold, and fails the test if it does not within [`PATIENCE`].
pub fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < PATIENCE, "timed out waiting until {what}");
        thread::sleep(Duration::from_millis(2));
    }
}

/// How many items wait in the spool.
pub fn spooled(telemetry: &Telemetry) -> usize {
    telemetry.spool_folder().entries().len()
}

/// Makes the uploader finish a pass over the spool before returning.
pub fn settle(telemetry: &Telemetry) {
    telemetry.flush(PATIENCE);
}
