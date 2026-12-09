//! The cache through its public calls, against local stub servers. `retry` drives the
//! download thread's scheduler a step at a time on a clock it sets.

mod retry;

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use vellum_net::Limits;

use super::*;
use crate::download::agent;

#[test]
fn a_cache_path_without_a_folder_is_an_error_not_a_panic() {
    assert!(download::write_atomically(Path::new(""), b"x").is_err());
    let file = std::env::temp_dir().join(format!("vellum-art-{}", std::process::id()));
    std::fs::write(&file, b"not a folder").unwrap();
    assert!(download::write_atomically(&file.join("image.jpg"), b"x").is_err());
    let _ = std::fs::remove_file(&file);
}

const ID: &str = "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d";
const OTHER: &str = "1a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d";

fn path(id: &str) -> String {
    format!("/art_crop/front/{}/{}/{id}.jpg", &id[0..1], &id[1..2])
}

fn back(id: &str) -> String {
    format!("/large/{}/{}/{id}.jpg", &id[0..1], &id[1..2])
}

/// Both hosts at one stub server's origin.
fn both(origin: &str) -> Origins<'_> {
    Origins {
        cards: origin,
        backs: origin,
    }
}

struct Request {
    line: String,
    user_agent: Option<String>,
    at: Instant,
}

/// A local HTTP server answering each connection with the next of `answers`, and
/// reporting each request it gets.
fn stub(answers: Vec<(u16, &'static [u8])>) -> (String, mpsc::Receiver<Request>) {
    stub_with(
        answers
            .into_iter()
            .map(|(status, body)| (status, "", body))
            .collect(),
    )
}

/// [`stub`] whose answers carry extra header lines, each ending in `\r\n`. An answer that
/// gives its own `Content-Length` is sent with it, so that a body can be cut short.
fn stub_with(
    answers: Vec<(u16, &'static str, &'static [u8])>,
) -> (String, mpsc::Receiver<Request>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for (status, headers, body) in answers {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut user_agent = None;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                if header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':')
                    && name.eq_ignore_ascii_case("user-agent")
                {
                    user_agent = Some(value.trim().to_owned());
                }
            }
            tx.send(Request {
                line: line.trim().to_owned(),
                user_agent,
                at: Instant::now(),
            })
            .unwrap();
            let length = if headers.contains("Content-Length") {
                String::new()
            } else {
                format!("Content-Length: {}\r\n", body.len())
            };
            write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Type: image/jpeg\r\n{length}{headers}Connection: close\r\n\r\n",
            )
            .unwrap();
            stream.write_all(body).unwrap();
        }
    });
    (origin, rx)
}

/// A local HTTP server that answers one request with the start of a body longer than it
/// sends, says so on the returned channel, and then holds the connection open until the
/// returned sender drops.
fn holding() -> (String, mpsc::Receiver<()>, mpsc::Sender<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (started, start) = mpsc::channel();
    let (release, wait) = mpsc::channel::<()>();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line.trim().is_empty() {
                break;
            }
        }
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: 100000\r\n\r\npartial"
        )
        .unwrap();
        stream.flush().unwrap();
        started.send(()).unwrap();
        let _ = wait.recv();
    });
    (origin, start, release)
}

/// A fresh directory, removed when the guard drops.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn cache_dir() -> (TempDir, PathBuf) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("vellum-art-{}-{n}", std::process::id()));
    fs::create_dir_all(&path).unwrap();
    (TempDir(path.clone()), path)
}

#[test]
fn a_hit_is_served_from_disk_without_a_request() {
    let (_dir, dir) = cache_dir();
    let file = dir.join(&path(ID)[1..]);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, b"cached").unwrap();
    let (origin, requests) = stub(vec![]);

    let cache = ArtCache::new(dir, both(&origin));
    assert_eq!(cache.get(&path(ID)).unwrap(), b"cached");
    assert!(requests.try_recv().is_err());
}

#[test]
fn a_miss_downloads_once_and_caches_the_image() {
    let (_dir, dir) = cache_dir();
    let (origin, requests) = stub(vec![(200, b"image")]);
    let cache = ArtCache::new(dir.clone(), both(&origin));

    assert_eq!(cache.get(&path(ID)).unwrap(), b"image");
    assert_eq!(cache.get(&path(ID)).unwrap(), b"image");

    let request = requests.recv().unwrap();
    assert_eq!(request.line, format!("GET {} HTTP/1.1", path(ID)));
    assert_eq!(
        request.user_agent.as_deref(),
        Some(concat!("ProjectVellum/", env!("CARGO_PKG_VERSION")))
    );
    assert!(requests.try_recv().is_err(), "the second get was a hit");
    assert_eq!(fs::read(dir.join(&path(ID)[1..])).unwrap(), b"image");
}

#[test]
fn two_arts_of_one_card_are_cached_under_their_own_keys() {
    // Two printings of one card differ only in their Scryfall ids, which are the keys.
    let (_dir, dir) = cache_dir();
    let (origin, requests) = stub(vec![(200, b"first art"), (200, b"second art")]);
    let cache = ArtCache::new(dir.clone(), both(&origin));

    assert_eq!(cache.get(&path(ID)).unwrap(), b"first art");
    assert_eq!(cache.get(&path(OTHER)).unwrap(), b"second art");
    // Each is a hit now, and neither overwrote the other.
    assert_eq!(cache.get(&path(ID)).unwrap(), b"first art");
    assert_eq!(cache.get(&path(OTHER)).unwrap(), b"second art");
    assert_ne!(path(ID), path(OTHER));
    assert_eq!(requests.iter().take(2).count(), 2);
    assert!(requests.try_recv().is_err());
}

#[test]
fn a_failed_get_answers_its_first_error_and_caches_nothing() {
    let (_dir, dir) = cache_dir();
    let (origin, requests) = stub(vec![(500, b"broken")]);
    let cache = ArtCache::new(dir.clone(), both(&origin));

    assert!(matches!(cache.get(&path(ID)), Err(ArtError::Download(_))));
    assert!(requests.recv().is_ok());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn a_missing_image_answers_missing_at_once_from_then_on() {
    let (_dir, dir) = cache_dir();
    let (origin, requests) = stub(vec![(404, b"missing")]);
    let cache = ArtCache::new(dir.clone(), both(&origin));

    assert!(matches!(cache.get(&path(ID)), Err(ArtError::Missing)));
    assert!(requests.recv().is_ok());
    assert!(matches!(cache.request(&path(ID)), Err(ArtError::Missing)));
    assert!(requests.try_recv().is_err());
    assert!(!dir.join(&path(ID)[1..]).exists());
}

#[test]
fn every_answer_raises_the_signal() {
    let (_dir, dir) = cache_dir();
    let (origin, _requests) = stub(vec![(200, b"image")]);
    let cache = ArtCache::new(dir, both(&origin));
    let seen = cache.answered().count();

    let Ok(Fetch::Queued(answer)) = cache.request(&path(ID)) else {
        panic!("a miss is queued");
    };
    assert_ne!(cache.answered().wait_past(seen), seen);
    assert!(
        answer.try_recv().unwrap().is_ok(),
        "the answer came before the signal"
    );
}

#[test]
fn a_card_back_downloads_from_the_back_host() {
    let (_dir, dir) = cache_dir();
    let (cards, card_requests) = stub(vec![]);
    let (backs, back_requests) = stub(vec![(200, b"back")]);
    let cache = ArtCache::new(
        dir.clone(),
        Origins {
            cards: &cards,
            backs: &backs,
        },
    );
    let asked = format!("/backs{}", back(ID));

    assert_eq!(cache.get(&asked).unwrap(), b"back");

    let request = back_requests.recv().unwrap();
    assert_eq!(request.line, format!("GET {} HTTP/1.1", back(ID)));
    assert!(card_requests.try_recv().is_err());
    assert_eq!(fs::read(dir.join(&asked[1..])).unwrap(), b"back");
}

#[test]
fn a_request_answers_the_path_now_or_when_the_download_finishes() {
    let (_dir, dir) = cache_dir();
    let (origin, requests) = stub(vec![(200, b"image")]);
    let cache = ArtCache::new(dir.clone(), both(&origin));
    let file = dir.join(&path(ID)[1..]);

    let Ok(Fetch::Queued(answer)) = cache.request(&path(ID)) else {
        panic!("a miss is queued");
    };
    assert_eq!(answer.recv().unwrap().unwrap(), file);
    assert!(requests.recv().is_ok());
    let Ok(Fetch::Cached(cached)) = cache.request(&path(ID)) else {
        panic!("a hit is answered at once");
    };
    assert_eq!(cached, file);
}

#[test]
fn downloads_are_spaced_apart() {
    let (_dir, dir) = cache_dir();
    let (origin, requests) = stub(vec![(200, b"one"), (200, b"two")]);
    let cache = ArtCache::new(dir, both(&origin));

    cache.get(&path(ID)).unwrap();
    cache.get(&path(OTHER)).unwrap();

    let first = requests.recv().unwrap().at;
    let second = requests.recv().unwrap().at;
    assert!(second.duration_since(first) >= INTERVAL);
}

#[test]
fn dropping_the_cache_abandons_a_download_and_ends_its_thread() {
    let (_dir, dir) = cache_dir();
    let (origin, started, release) = holding();
    let cache = ArtCache::new(dir.clone(), both(&origin));
    let Ok(Fetch::Queued(answer)) = cache.request(&path(ID)) else {
        panic!("a miss is queued");
    };
    started.recv().unwrap();

    let dropping = Instant::now();
    drop(cache);
    let waited = dropping.elapsed();

    // Without the read timeout the drop would wait for the agent's 30-second limit; the
    // bound is far above `READ_TIMEOUT` so that a slow machine does not fail it.
    assert!(
        waited < Duration::from_secs(10),
        "the drop waited {waited:?}"
    );
    assert!(
        !matches!(answer.recv(), Ok(Ok(_))),
        "nothing was downloaded"
    );
    assert!(!dir.join(&path(ID)[1..]).exists());
    drop(release);
}

#[test]
fn a_silent_origin_returns_a_download_error_with_short_limits() {
    let (_dir, dir) = cache_dir();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (release, held) = mpsc::channel::<()>();
    let (accepted, connected) = mpsc::channel();
    let server = thread::spawn(move || {
        let (_stream, _) = listener.accept().unwrap();
        accepted.send(()).unwrap();
        let _ = held.recv();
    });
    let short = Duration::from_millis(50);
    let cache = ArtCache::with_limits(
        dir,
        both(&origin),
        Limits {
            connect: short,
            read: short,
            total: short,
        },
    );
    // `get` makes one attempt; `request` retries transient failures.
    assert!(matches!(cache.get(&path(ID)), Err(ArtError::Download(_))));
    connected
        .recv_timeout(Duration::from_secs(10))
        .expect("the request reached the silent origin");
    drop(cache);
    drop(release);
    server.join().unwrap();
}

#[test]
fn nowhere_fails_at_once_without_a_connection() {
    let (_dir, dir) = cache_dir();
    let mut downloader = Downloader::new(
        dir.clone(),
        Origins::NOWHERE,
        Limits::IMAGES,
        Arc::new(System),
    );

    for asked in [path(ID), format!("/backs{}", back(ID))] {
        let (job, answer) = retry::job(&asked);
        downloader.accept(job);
        assert!(matches!(answer.try_recv(), Ok(Err(ArtError::Download(_)))));
    }
    assert!(!downloader.step(), "nothing was left to try");
    assert_eq!(downloader.started, 0, "no download was started");
    assert_eq!(downloader.last, None, "nothing waited on the interval");

    let cache = ArtCache::new(dir.clone(), Origins::NOWHERE);
    assert!(matches!(cache.get(&path(ID)), Err(ArtError::Download(_))));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn only_scryfall_image_paths_are_served() {
    let (_dir, dir) = cache_dir();
    let (origin, requests) = stub(vec![]);
    let cache = ArtCache::new(dir, both(&origin));
    for bad in [
        "/art_crop/front/1/a/0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d.jpg",
        "/art_crop/front/0/a/../../0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d.jpg",
        "/png/front/0/a/0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d.jpg",
        "/art_crop/left/0/a/0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d.jpg",
        "/art_crop/front/0/a/0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4D.jpg",
        "/art_crop/front/0/a/0a1b2c3d.jpg",
        "/large/0/a/0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d.jpg",
        "/backs/art_crop/0/a/0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d.jpg",
        "/backs/large/0/a/../0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d.jpg",
        "/backs/large/front/0/a/0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d.jpg",
        "/",
    ] {
        assert!(matches!(cache.get(bad), Err(ArtError::NotAnImage)), "{bad}");
    }
    assert!(requests.try_recv().is_err());
}

#[test]
fn the_agent_waits_as_long_as_the_registered_image_limits() {
    let limits = vellum_net::registered("images").expect("the image downloader is registered");
    assert_eq!(limits, Limits::IMAGES);
    let agent = agent(limits);
    let timeouts = agent.config().timeouts();
    assert_eq!(timeouts.connect, Some(limits.connect));
    assert_eq!(agent.config().timeout_per_read(), Some(limits.read));
    assert_eq!(timeouts.global, Some(limits.total));
    assert_eq!(READ_TIMEOUT, limits.read);
}
