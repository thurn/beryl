//! The updater against a stub server: an HTTP stub in memory with a clock that never waits for
//! the polls themselves, and a local TCP server for what only the real client shows (its
//! headers, and a close during a download).

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{self, BufRead, BufReader, Cursor, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::mpsc;
use std::thread;

use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};

use super::*;
use crate::fetch::{Response, Ureq};
use crate::key::{ALGORITHM, PublicKey, encode_base64};
use crate::paths::MANIFEST;

const PLATFORM: &str = "macos-arm64";
const ORIGIN: &str = "https://updates.test";
const MANIFEST_URL: &str = "https://updates.test/channel/public/macos-arm64.json";
const SHA: &str = "1111111111111111111111111111111111111111";
const RUNNING: &str = "0000000000000000000000000000000000000000";

/// A test signing key, which no build trusts.
fn secret() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

fn keys() -> Keys {
    let mut bytes = ALGORITHM.to_vec();
    bytes.extend([7; 8]);
    bytes.extend(secret().verifying_key().to_bytes());
    Keys::one(PublicKey::parse(&encode_base64(&bytes)).unwrap())
}

/// A minisign signature file over `bytes` by [`secret`].
fn sign(bytes: &[u8]) -> Vec<u8> {
    let key = secret();
    let signature = key.sign(bytes).to_bytes();
    let mut blob = ALGORITHM.to_vec();
    blob.extend([7; 8]);
    blob.extend(signature);
    let comment = "timestamp:1764669600";
    let mut covered = signature.to_vec();
    covered.extend_from_slice(comment.as_bytes());
    let global = key.sign(&covered).to_bytes();
    format!(
        "untrusted comment: test\n{}\ntrusted comment: {comment}\n{}\n",
        encode_base64(&blob),
        encode_base64(&global)
    )
    .into_bytes()
}

fn sha256(bytes: &[u8]) -> String {
    crate::verify::hex(&Sha256::digest(bytes))
}

/// A manifest for version [`SHA`] at `serial` listing `files` as `(path, contents)`.
fn manifest(serial: u64, files: &[(&str, &[u8])]) -> Vec<u8> {
    let grouped: Vec<_> = files
        .iter()
        .map(|&(path, contents)| (path, contents, "base"))
        .collect();
    grouped_manifest(SHA, serial, &grouped)
}

fn grouped_manifest(sha: &str, serial: u64, files: &[(&str, &[u8], &str)]) -> Vec<u8> {
    let files: Vec<_> = files
        .iter()
        .map(|(path, contents, group)| {
            serde_json::json!({"path": path, "sha256": sha256(contents),
                "size": contents.len(), "group": group})
        })
        .collect();
    serde_json::to_vec(&serde_json::json!({
        "format": 1, "serial": serial, "sha": sha, "built_at": "2026-12-02T10:00:00Z",
        "platform": PLATFORM, "interface": [1, 1], "save_format": 16, "files": files,
    }))
    .unwrap()
}

fn revoked_manifest(bytes: &[u8], bad: &[&str]) -> Vec<u8> {
    let mut value: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    value["bad"] = serde_json::json!(bad);
    serde_json::to_vec(&value).unwrap()
}

mod compressed;
mod host;
mod integrity;
mod optional;
mod patch;
mod report;
mod serial;

/// One answer of the stub.
struct Answer {
    status: u16,
    etag: Option<String>,
    body: Vec<u8>,
}

fn public_validator(bytes: &[u8]) -> String {
    crate::fetch::public_etag(&sha256(bytes))
}

fn ok(body: &[u8]) -> Answer {
    Answer {
        status: 200,
        etag: None,
        body: body.to_vec(),
    }
}

/// A request the stub saw: its address, `If-None-Match` and first byte.
type Seen = (String, Option<String>, u64);

/// An HTTP stub that answers each address from a queue, and fails a request whose queue is
/// empty as a network failure would. A request for a file's compressed copy
/// (`files/<sha256>.zst`) or patch (`files/<sha256>.from-<base>`) with nothing queued gets a
/// 404, as from a bucket that holds neither, and is not recorded in `seen`, so that a test of
/// something else need not answer it.
#[derive(Clone, Default)]
struct Stub {
    answers: Arc<Mutex<HashMap<String, VecDeque<Answer>>>>,
    seen: Arc<Mutex<Vec<Seen>>>,
    /// Addresses whose next answer's body fails after its bytes, as a dropped connection does.
    cut: Arc<Mutex<HashSet<String>>>,
}

impl Stub {
    fn answer(&self, url: &str, answer: Answer) -> &Self {
        self.answers
            .lock()
            .unwrap()
            .entry(url.to_owned())
            .or_default()
            .push_back(answer);
        self
    }

    /// The manifest and its signature, once each.
    fn manifest(&self, bytes: &[u8]) -> &Self {
        self.answer(MANIFEST_URL, ok(bytes))
            .answer(&format!("{MANIFEST_URL}.sig"), ok(&sign(bytes)))
    }

    fn file(&self, contents: &[u8], answer: Answer) -> &Self {
        self.answer(&format!("{ORIGIN}/files/{}", sha256(contents)), answer)
    }

    /// Queues an answer to the request for the compressed copy of `contents`.
    fn copy(&self, contents: &[u8], answer: Answer) -> &Self {
        self.answer(&format!("{ORIGIN}/files/{}.zst", sha256(contents)), answer)
    }

    /// Makes the body of the next answer to `url` fail after its bytes.
    fn cut(&self, url: &str) -> &Self {
        self.cut.lock().unwrap().insert(url.to_owned());
        self
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

impl Http for Stub {
    fn get(&self, request: &Request<'_>) -> io::Result<Response> {
        let queued = self
            .answers
            .lock()
            .unwrap()
            .get_mut(request.url)
            .and_then(VecDeque::pop_front);
        if queued.is_none()
            && Path::new(request.url)
                .extension()
                .is_some_and(|ext| ext == "zst" || ext.to_string_lossy().starts_with("from-"))
        {
            return Ok(Response {
                status: 404,
                etag: None,
                body: Box::new(io::empty()),
            });
        }
        self.seen.lock().unwrap().push((
            request.url.to_owned(),
            request.etag.map(str::to_owned),
            request.from,
        ));
        let answer =
            queued.ok_or_else(|| io::Error::new(io::ErrorKind::ConnectionRefused, "no answer"))?;
        let body: Box<dyn Read + Send> = if self.cut.lock().unwrap().remove(request.url) {
            Box::new(Cursor::new(answer.body).chain(Dropped))
        } else {
            Box::new(Cursor::new(answer.body))
        };
        Ok(Response {
            status: answer.status,
            etag: answer.etag,
            body,
        })
    }
}

/// A body's end that fails as a dropped connection does.
struct Dropped;

impl Read for Dropped {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::ConnectionReset, "dropped"))
    }
}

/// A clock that records each wait and returns at once.
#[derive(Default)]
struct FakeClock {
    waits: Mutex<Vec<Duration>>,
}

impl Clock for FakeClock {
    fn wait(&self, _: &Shared, duration: Duration) {
        self.waits.lock().unwrap().push(duration);
    }
}

fn config(dir: &Path, origin: &str) -> Config {
    Config {
        origin: origin.to_owned(),
        keys: keys(),
        layout: Layout::new(dir),
        platform: PLATFORM.to_owned(),
        interface_major: 1,
        sha: RUNNING.to_owned(),
        serial: 10,
        host: None,
        report: super::report::quiet,
    }
}

fn poller(dir: &Path, stub: &Stub) -> (Poller, Arc<FakeClock>) {
    let clock = Arc::new(FakeClock::default());
    let poller = Poller::new(
        config(dir, ORIGIN),
        Box::new(stub.clone()),
        Arc::clone(&clock) as Arc<dyn Clock>,
        Arc::new(Shared::default()),
    );
    (poller, clock)
}

/// Every file under `dir`, relative to it, sorted.
fn files_under(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        let Ok(entries) = fs::read_dir(&next) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let relative = path.strip_prefix(dir).unwrap();
                found.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found.sort();
    found
}

#[test]
fn a_complete_update_builds_the_version_and_empties_staging() {
    let dir = tempfile::tempdir().unwrap();
    let (library, assets) = (b"library".as_slice(), b"assets".as_slice());
    let bytes = manifest(
        11,
        &[("libvellum.dylib", library), ("assets/pack.bin", assets)],
    );
    let stub = Stub::default();
    stub.manifest(&bytes)
        .file(library, ok(library))
        .file(assets, ok(assets));
    let (mut poller, _) = poller(dir.path(), &stub);
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    let layout = Layout::new(dir.path());
    assert!(layout.is_complete(SHA));
    assert_eq!(
        fs::read(layout.version(SHA).join("assets/pack.bin")).unwrap(),
        assets
    );
    assert_eq!(fs::read(layout.manifest(SHA)).unwrap(), bytes);
    assert!(files_under(&layout.staging()).is_empty());
    assert_eq!(poller.shared.ready.lock().unwrap().as_deref(), Some(SHA));
}

#[test]
fn a_truncated_download_resumes_from_where_it_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let contents: Vec<u8> = (0..=255).cycle().take(1000).collect();
    let bytes = manifest(11, &[("libvellum.dylib", &contents)]);
    let stub = Stub::default();
    stub.manifest(&bytes)
        .file(&contents, ok(&contents[..400]))
        .file(
            &contents,
            Answer {
                status: 206,
                etag: None,
                body: contents[400..].to_vec(),
            },
        );
    let (mut poller, clock) = poller(dir.path(), &stub);
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    let froms: Vec<u64> = stub
        .seen()
        .into_iter()
        .filter(|(url, _, _)| url.contains("/files/"))
        .map(|(_, _, from)| from)
        .collect();
    assert_eq!(froms, [0, 400]);
    assert_eq!(*clock.waits.lock().unwrap(), [FIRST_RETRY]);
    let layout = Layout::new(dir.path());
    assert_eq!(
        fs::read(layout.version(SHA).join("libvellum.dylib")).unwrap(),
        contents
    );
}

#[test]
fn retries_wait_longer_each_time_up_to_half_an_hour() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = manifest(11, &[("libvellum.dylib", b"library")]);
    let stub = Stub::default();
    stub.manifest(&bytes);
    for _ in 0..12 {
        stub.file(
            b"library",
            Answer {
                status: 503,
                etag: None,
                body: Vec::new(),
            },
        );
    }
    stub.file(b"library", ok(b"library"));
    let (mut poller, clock) = poller(dir.path(), &stub);
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    let seconds: Vec<u64> = clock
        .waits
        .lock()
        .unwrap()
        .iter()
        .map(Duration::as_secs)
        .collect();
    assert_eq!(
        seconds,
        [5, 10, 20, 40, 80, 160, 320, 640, 1280, 1800, 1800, 1800]
    );
}

#[test]
fn a_file_whose_hash_differs_is_deleted_and_nothing_of_the_version_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (good, bad) = (b"good".as_slice(), b"right".as_slice());
    let bytes = manifest(11, &[("a.bin", good), ("b.bin", bad)]);
    let stub = Stub::default();
    stub.manifest(&bytes)
        .file(good, ok(good))
        .file(bad, ok(b"wrong"));
    let (mut poller, _) = poller(dir.path(), &stub);
    assert!(matches!(poller.poll(), Outcome::Mismatch(_)));
    let layout = Layout::new(dir.path());
    assert!(files_under(&layout.staging()).is_empty());
    assert!(files_under(&layout.store()).is_empty());
    assert!(files_under(&layout.versions()).is_empty());
    assert_eq!(poller.shared.ready.lock().unwrap().clone(), None);
}

#[test]
fn a_manifest_with_a_bad_signature_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = revoked_manifest(
        &manifest(11, &[("libvellum.dylib", b"library")]),
        &[RUNNING],
    );
    // A valid signature, but over another manifest.
    let signature = sign(&manifest(12, &[("libvellum.dylib", b"library")]));
    let stub = Stub::default();
    stub.answer(MANIFEST_URL, ok(&bytes))
        .answer(&format!("{MANIFEST_URL}.sig"), ok(&signature))
        .file(b"library", ok(b"library"));
    let (mut poller, _) = poller(dir.path(), &stub);
    assert_eq!(poller.poll(), Outcome::Refused(Refusal::Signature));
    assert!(files_under(dir.path()).is_empty());
}

#[test]
fn signed_revocations_clear_a_ready_target_and_reach_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::default();
    stub.manifest(&manifest(11, &[("libvellum.dylib", b"library")]))
        .file(b"library", ok(b"library"));
    let (mut poller, _) = poller(dir.path(), &stub);
    let signals = Signals(Arc::clone(&poller.shared));
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    assert_eq!(signals.ready().as_deref(), Some(SHA));
    assert!(!signals.running_revoked());

    // Even when the new target is itself revoked, the signed revocations take effect.
    let refused = revoked_manifest(
        &manifest(12, &[("libvellum.dylib", b"revoked")]),
        &[RUNNING, SHA],
    );
    stub.manifest(&refused);
    assert_eq!(
        poller.poll(),
        Outcome::Refused(Refusal::Bad(SHA.to_owned()))
    );
    assert_eq!(
        stub.seen().len(),
        5,
        "the second poll only fetched the manifest and signature"
    );
    assert!(signals.running_revoked());
    assert_eq!(signals.ready(), None);

    let current = Current::read(&Layout::new(dir.path()).current_file())
        .unwrap()
        .unwrap();
    assert!(current.is_bad(RUNNING));
    assert!(current.is_bad(SHA));
}

#[test]
fn a_revoked_running_version_waits_for_the_latest_accepted_replacement() {
    const REPLACEMENT: &str = "3333333333333333333333333333333333333333";
    let dir = tempfile::tempdir().unwrap();
    let next = grouped_manifest(
        REPLACEMENT,
        12,
        &[("libvellum.dylib", b"replacement", "base")],
    );
    let next = revoked_manifest(&next, &[RUNNING]);
    let stub = Stub::default();
    stub.manifest(&manifest(11, &[("libvellum.dylib", b"library")]))
        .file(b"library", ok(b"library"))
        .manifest(&next);
    let (mut poller, _) = poller(dir.path(), &stub);
    let signals = Signals(Arc::clone(&poller.shared));
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));

    poller.shared.flags().stop = true;
    assert_eq!(poller.poll(), Outcome::Stopped);
    assert!(signals.running_revoked());
    assert_eq!(signals.ready(), None);

    poller.shared.flags().stop = false;
    stub.manifest(&next)
        .file(b"replacement", ok(b"replacement"));
    assert_eq!(poller.poll(), Outcome::Built(REPLACEMENT.to_owned()));
    assert_eq!(signals.ready().as_deref(), Some(REPLACEMENT));
}

#[test]
fn a_commit_marked_bad_during_the_poll_is_skipped() {
    struct MarkBadDuringPoll {
        stub: Stub,
        layout: Layout,
    }
    impl Http for MarkBadDuringPoll {
        fn get(&self, request: &Request<'_>) -> io::Result<Response> {
            if request.url.strip_prefix(MANIFEST_URL) == Some(".sig") {
                let path = self.layout.current_file();
                let mut current = Current::new(RUNNING.into(), 10, "public".into());
                current.mark_bad(SHA);
                current.write(&path).unwrap();
            }
            self.stub.get(request)
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::default();
    stub.manifest(&manifest(11, &[("libvellum.dylib", b"library")]));
    let (mut poller, _) = poller(dir.path(), &stub);
    poller.http = Box::new(MarkBadDuringPoll {
        stub: stub.clone(),
        layout: Layout::new(dir.path()),
    });

    assert_eq!(
        poller.poll(),
        Outcome::Refused(Refusal::Bad(SHA.to_owned()))
    );
    assert_eq!(stub.seen().len(), 2);
    assert_eq!(poller.shared.ready(), None);
}

#[test]
fn a_manifest_with_a_lower_serial_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path());
    Current::new(RUNNING.to_owned(), 20, "public".to_owned())
        .write(&layout.current_file())
        .unwrap();
    let stub = Stub::default();
    stub.manifest(&manifest(19, &[("libvellum.dylib", b"library")]))
        .file(b"library", ok(b"library"));
    let (mut poller, _) = poller(dir.path(), &stub);
    assert_eq!(
        poller.poll(),
        Outcome::Refused(Refusal::Serial {
            manifest: 19,
            current: 20
        })
    );
    assert_eq!(files_under(dir.path()), ["update/current.json"]);
}

#[test]
fn a_manifest_whose_path_escapes_the_version_folder_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::default();
    stub.manifest(&manifest(11, &[("../../escape", b"library")]))
        .file(b"library", ok(b"library"));
    let (mut poller, _) = poller(dir.path(), &stub);
    assert!(matches!(poller.poll(), Outcome::Refused(Refusal::Path(_))));
    assert!(files_under(dir.path()).is_empty());
}

#[test]
fn an_unchanged_manifest_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = manifest(11, &[("libvellum.dylib", b"library")]);
    let validator = public_validator(&bytes);
    let stub = Stub::default();
    stub.answer(
        MANIFEST_URL,
        Answer {
            status: 200,
            etag: Some(validator.clone()),
            body: bytes.clone(),
        },
    )
    .answer(&format!("{MANIFEST_URL}.sig"), ok(&sign(&bytes)))
    .file(b"library", ok(b"library"))
    .answer(
        MANIFEST_URL,
        Answer {
            status: 304,
            etag: Some(validator.clone()),
            body: Vec::new(),
        },
    );
    let (mut poller, _) = poller(dir.path(), &stub);
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    let before = files_under(dir.path());
    let requests = stub.seen().len();
    assert_eq!(poller.poll(), Outcome::Unchanged);
    let seen = stub.seen();
    assert_eq!(seen.len(), requests + 1);
    assert_eq!(seen.last().unwrap().1.as_deref(), Some(validator.as_str()));
    assert_eq!(files_under(dir.path()), before);
}

#[test]
fn an_unknown_response_tag_is_not_echoed() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = manifest(11, &[("libvellum.dylib", b"library")]);
    let stub = Stub::default();
    stub.answer(
        MANIFEST_URL,
        Answer {
            status: 200,
            etag: Some("\"client-tracking-tag\"".to_owned()),
            body: bytes.clone(),
        },
    )
    .answer(&format!("{MANIFEST_URL}.sig"), ok(&sign(&bytes)))
    .file(b"library", ok(b"library"))
    .manifest(&bytes);
    let (mut poller, _) = poller(dir.path(), &stub);
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    assert_eq!(poller.poll(), Outcome::Present(SHA.to_owned()));
    let manifest_requests: Vec<_> = stub
        .seen()
        .into_iter()
        .filter(|(url, _, _)| url == MANIFEST_URL)
        .collect();
    assert_eq!(manifest_requests.len(), 2);
    assert_eq!(manifest_requests[1].1, None);
}

#[test]
fn an_invalid_signature_does_not_cache_a_validator() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = manifest(11, &[("libvellum.dylib", b"library")]);
    let validator = public_validator(&bytes);
    let stub = Stub::default();
    stub.answer(
        MANIFEST_URL,
        Answer {
            status: 200,
            etag: Some(validator),
            body: bytes.clone(),
        },
    )
    .answer(&format!("{MANIFEST_URL}.sig"), ok(&sign(b"other")))
    .manifest(&bytes)
    .file(b"library", ok(b"library"));
    let (mut poller, _) = poller(dir.path(), &stub);
    assert_eq!(poller.poll(), Outcome::Refused(Refusal::Signature));
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    let manifest_requests: Vec<_> = stub
        .seen()
        .into_iter()
        .filter(|(url, _, _)| url == MANIFEST_URL)
        .collect();
    assert_eq!(manifest_requests.len(), 2);
    assert_eq!(manifest_requests[1].1, None);
}

#[test]
fn a_channel_change_does_not_reuse_the_previous_validator() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = manifest(11, &[("libvellum.dylib", b"library")]);
    let validator = public_validator(&bytes);
    let canary_url = format!("{ORIGIN}/channel/canary/{PLATFORM}.json");
    let stub = Stub::default();
    stub.answer(
        MANIFEST_URL,
        Answer {
            status: 200,
            etag: Some(validator),
            body: bytes.clone(),
        },
    )
    .answer(&format!("{MANIFEST_URL}.sig"), ok(&sign(&bytes)))
    .file(b"library", ok(b"library"))
    .answer(&canary_url, ok(&bytes))
    .answer(&format!("{canary_url}.sig"), ok(&sign(&bytes)));
    let (mut poller, _) = poller(dir.path(), &stub);
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));

    let layout = Layout::new(dir.path());
    Current::new(RUNNING.to_owned(), 10, "canary".to_owned())
        .write(&layout.current_file())
        .unwrap();
    assert_eq!(poller.poll(), Outcome::Present(SHA.to_owned()));
    let canary_request = stub
        .seen()
        .into_iter()
        .find(|(url, _, _)| url == &canary_url)
        .expect("canary manifest should be requested");
    assert_eq!(canary_request.1, None);
}

#[test]
fn downloads_pause_between_pieces_during_a_game() {
    let dir = tempfile::tempdir().unwrap();
    let contents = vec![9; PIECE * 2 + 10];
    let stub = Stub::default();
    stub.manifest(&manifest(11, &[("libvellum.dylib", &contents)]))
        .file(&contents, ok(&contents));
    let (mut poller, clock) = poller(dir.path(), &stub);
    poller.shared.playing.store(true, Ordering::Relaxed);
    assert_eq!(poller.poll(), Outcome::Built(SHA.to_owned()));
    assert_eq!(*clock.waits.lock().unwrap(), [PLAYING_PAUSE, PLAYING_PAUSE]);
}

#[test]
fn a_build_without_a_host_or_key_does_not_start_the_updater() {
    let dir = tempfile::tempdir().unwrap();
    let compiled = Config::compiled(Layout::new(dir.path()), RUNNING, 1, 1);
    assert_eq!(
        compiled.is_some(),
        !UPDATE_HOST.is_empty() && Keys::compiled().can_verify() && platform().is_some()
    );
}

#[test]
fn check_now_polls_again_before_the_half_hour() {
    struct Counting(Mutex<mpsc::Sender<()>>);
    impl Http for Counting {
        fn get(&self, _: &Request<'_>) -> io::Result<Response> {
            let _ = self.0.lock().unwrap().send(());
            Err(io::Error::new(io::ErrorKind::ConnectionRefused, "offline"))
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let (polled, polls) = mpsc::channel();
    let updater = Updater::start(
        config(dir.path(), ORIGIN),
        Box::new(Counting(Mutex::new(polled))),
        || {},
    );
    // A timeout here only catches a hang.
    polls.recv_timeout(Duration::from_secs(60)).unwrap();
    updater.check_now();
    polls.recv_timeout(Duration::from_secs(60)).unwrap();
    drop(updater);
    assert!(files_under(dir.path()).is_empty());
}

/// A local HTTP server that answers the manifest and its signature, then answers the file's
/// request with the start of its body and holds the connection until the test ends. It sends
/// each request's header lines on the returned channel.
fn holding(bytes: Vec<u8>, size: usize) -> (String, mpsc::Receiver<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    let signature = sign(&bytes);
    thread::spawn(move || {
        let mut held = Vec::new();
        for body in [bytes, signature, Vec::new()] {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut lines = Vec::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                lines.push(line.trim().to_owned());
            }
            let _ = tx.send(lines);
            if body.is_empty() {
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\n\r\npartial"
                );
                let _ = stream.flush();
                held.push(stream);
            } else {
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            }
        }
        // Holds the file's connection open until the process's other tests end.
        thread::sleep(Duration::from_secs(600));
        drop(held);
    });
    (origin, rx)
}

#[test]
fn closing_mid_download_stops_and_joins_the_thread_and_keeps_the_partial_file() {
    let dir = tempfile::tempdir().unwrap();
    let contents = vec![1; 100_000];
    let bytes = manifest(11, &[("libvellum.dylib", &contents)]);
    let (origin, requests) = holding(bytes, contents.len());
    let updater = Updater::start(
        config(dir.path(), &origin),
        Box::new(Ureq::loopback(RUNNING)),
        || {},
    );
    let mut heads = Vec::new();
    for _ in 0..3 {
        // A timeout here only catches a hang.
        heads.push(requests.recv_timeout(Duration::from_secs(60)).unwrap());
    }
    // Dropping the updater joins its thread, so the test reaching the next line shows that
    // the thread ended while the server still held the download open.
    drop(updater);
    for head in &heads {
        let user_agent = head[1..]
            .iter()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("user-agent"))
            .map(|(_, value)| value.trim());
        assert_eq!(user_agent, Some("Vellum/000000000000"), "{head:?}");
        let cookie = head[1..]
            .iter()
            .any(|line| line.to_ascii_lowercase().starts_with("cookie:"));
        assert!(!cookie, "{head:?}");
    }
    let layout = Layout::new(dir.path());
    // The server answered the request for the compressed copy, which comes first.
    assert!(layout.compressed_partial(&sha256(&contents)).is_file());
    assert!(!layout.version(SHA).join(MANIFEST).exists());
}
