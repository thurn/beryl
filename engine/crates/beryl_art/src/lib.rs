//! Card images from Scryfall, kept in a disk cache and downloaded through one queue.
//!
//! A card's record (`beryl_session::card_records`) gives each face's image URLs on Scryfall's
//! image host, such as `https://cards.scryfall.io/art_crop/front/a/b/ab12….jpg`, and the
//! card back's on its card back host, `https://backs.scryfall.io/large/0/a/0aee….jpg`. A client
//! asks for the same path, a back's under `/backs`. A hit is read from the cache; a miss
//! goes to a single download queue that fetches one image at a time, at least
//! [`INTERVAL`] apart, as Scryfall's API guidelines ask (<https://scryfall.com/docs/api>), and
//! writes it to the cache atomically. A failure is an [`ArtError`]; the next request for that
//! image tries again.
//!
//! Dropping the cache stops its download thread and waits for it. A download under way is
//! abandoned between two chunks of its body, and each read of the network waits at most
//! [`READ_TIMEOUT`], so the drop returns within about that long.

use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use beryl_threads::{Handle, spawn_named};

/// Scryfall's hosts for card images and for card backs.
pub const SCRYFALL: Origins<'static> = Origins {
    cards: "https://cards.scryfall.io",
    backs: "https://backs.scryfall.io",
};
/// The path prefix under which the UI asks for a card back.
const BACKS: &str = "/backs";
/// The least time between two downloads.
pub const INTERVAL: Duration = Duration::from_millis(100);
/// Scryfall's images are a few hundred kilobytes; anything far larger is not one.
const MAX_BYTES: u64 = 8 << 20;
/// The longest one read of the network may wait for data, which bounds how long dropping the
/// cache waits for a download under way. A transfer that stalls for longer fails, and the next
/// request for the image tries again.
pub const READ_TIMEOUT: Duration = Duration::from_secs(1);
/// The longest the download thread waits for a connection to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// How much of a body is read between two looks at the stop flag.
const CHUNK: usize = 16 << 10;
const VERSIONS: [&str; 3] = ["art_crop", "normal", "large"];
const SIDES: [&str; 2] = ["front", "back"];
const BACK_VERSIONS: [&str; 3] = ["small", "normal", "large"];

/// Where images download from: [`SCRYFALL`] in a shipped build. An empty origin is
/// [`Origins::NOWHERE`]'s: a miss on that host fails at once without opening a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Origins<'a> {
    pub cards: &'a str,
    pub backs: &'a str,
}

impl Origins<'static> {
    /// No host: every miss answers [`ArtError::Download`] at once, so a caller that draws a
    /// card without its scan, such as a headless run, never waits on a network.
    pub const NOWHERE: Self = Self {
        cards: "",
        backs: "",
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Host {
    Cards,
    Backs,
}

/// One image on Scryfall: a card's on its image host, `/<version>/<side>/<id[0]>/<id[1]>/<id>.jpg`,
/// or a card back on its back host, `/<version>/<id[0]>/<id[1]>/<id>.jpg`, asked for under
/// [`BACKS`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct Image {
    host: Host,
    /// The path the client asks for, which is also the file's in the cache.
    path: String,
    /// The path on its host.
    remote: String,
}

impl Image {
    /// Accepts exactly the paths of Scryfall's images, so a request can neither name another
    /// file on those hosts nor escape the cache directory.
    fn parse(path: &str) -> Option<Self> {
        if let Some(remote) = path.strip_prefix(BACKS) {
            let parts: Vec<&str> = remote.strip_prefix('/')?.split('/').collect();
            let [version, first, second, file] = parts[..] else {
                return None;
            };
            return (BACK_VERSIONS.contains(&version) && named(first, second, file)).then(|| {
                Self {
                    host: Host::Backs,
                    path: path.to_owned(),
                    remote: remote.to_owned(),
                }
            });
        }
        let parts: Vec<&str> = path.strip_prefix('/')?.split('/').collect();
        let [version, side, first, second, file] = parts[..] else {
            return None;
        };
        let ok = VERSIONS.contains(&version) && SIDES.contains(&side) && named(first, second, file);
        ok.then(|| Self {
            host: Host::Cards,
            path: path.to_owned(),
            remote: path.to_owned(),
        })
    }

    fn file(&self, dir: &Path) -> PathBuf {
        dir.join(&self.path[1..])
    }
}

/// Whether `<first>/<second>/<file>` names an image by a Scryfall id, filed under its first two
/// characters: `0/a/0a1b….jpg`.
fn named(first: &str, second: &str, file: &str) -> bool {
    let Some(id) = file.strip_suffix(".jpg") else {
        return false;
    };
    let uuid = id.len() == 36
        && id.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_digit() || ('a'..='f').contains(&c),
        });
    uuid && first == &id[0..1] && second == &id[1..2]
}

#[derive(Debug)]
pub enum ArtError {
    /// Not the path of a Scryfall image.
    NotAnImage,
    Download(String),
    Io(io::Error),
}

impl fmt::Display for ArtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAnImage => write!(f, "not a card image path"),
            Self::Download(e) => write!(f, "download failed: {e}"),
            Self::Io(e) => write!(f, "cache: {e}"),
        }
    }
}

struct Job {
    image: Image,
    reply: mpsc::SyncSender<Result<PathBuf, ArtError>>,
}

/// The cache and its download queue, whose thread ends when the cache drops.
pub struct ArtCache {
    dir: PathBuf,
    /// `None` only while the cache drops.
    jobs: Option<mpsc::Sender<Job>>,
    /// Raised when the cache drops, so that the thread abandons a download under way and the
    /// jobs still queued.
    stop: Arc<AtomicBool>,
    thread: Option<Handle<()>>,
}

impl ArtCache {
    /// A cache in `dir` that downloads misses from `origins`.
    pub fn new(dir: PathBuf, origins: Origins) -> Self {
        let (jobs, queue) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let downloader = Downloader::new(dir.clone(), origins, Arc::clone(&stop));
        let thread = spawn_named("beryl-art", move || downloader.run(&queue));
        Self {
            dir,
            jobs: Some(jobs),
            stop,
            thread: Some(thread),
        }
    }

    /// The cached file for the image at `path` if it is there now, or else a receiver that
    /// gets the file's path when the queue has downloaded it (or the error).
    pub fn request(&self, path: &str) -> Result<Fetch, ArtError> {
        let image = Image::parse(path).ok_or(ArtError::NotAnImage)?;
        let file = image.file(&self.dir);
        if file.is_file() {
            return Ok(Fetch::Cached(file));
        }
        let (reply, answer) = mpsc::sync_channel(1);
        self.jobs
            .as_ref()
            .ok_or_else(stopped)?
            .send(Job { image, reply })
            .map_err(|_| stopped())?;
        Ok(Fetch::Queued(answer))
    }

    /// The image at `path`, from the cache or, on a miss, downloaded. Blocks until it has it.
    pub fn get(&self, path: &str) -> Result<Vec<u8>, ArtError> {
        let file = match self.request(path)? {
            Fetch::Cached(file) => file,
            Fetch::Queued(answer) => answer.recv().map_err(|_| stopped())??,
        };
        fs::read(file).map_err(ArtError::Io)
    }
}

impl Drop for ArtCache {
    /// Stops the download thread and waits for it. A request still queued is answered by its
    /// receiver closing, which [`ArtCache::get`] reports as the queue having stopped.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn stopped() -> ArtError {
    ArtError::Download("the download queue stopped".into())
}

/// The answer to [`ArtCache::request`].
#[derive(Debug)]
pub enum Fetch {
    /// The image is in the cache at this path.
    Cached(PathBuf),
    /// The image is queued for download; its path, or the failure, arrives here.
    Queued(mpsc::Receiver<Result<PathBuf, ArtError>>),
}

/// The TLS the downloads use: the system's, except on Android (Cargo.toml).
#[cfg(not(target_os = "android"))]
const TLS: ureq::tls::TlsProvider = ureq::tls::TlsProvider::NativeTls;
#[cfg(target_os = "android")]
const TLS: ureq::tls::TlsProvider = ureq::tls::TlsProvider::Rustls;

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(format!("ProjectBeryl/{}", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(Duration::from_secs(30)))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_per_read(Some(READ_TIMEOUT))
        .tls_config(ureq::tls::TlsConfig::builder().provider(TLS).build())
        .build()
        .into()
}

struct Downloader {
    dir: PathBuf,
    /// Each host's origin, or `None` for a host that is nowhere.
    cards: Option<String>,
    backs: Option<String>,
    agent: ureq::Agent,
    last: Option<Instant>,
    /// How many downloads it has started, each of which opens a connection.
    started: usize,
    /// Raised when the cache drops.
    stop: Arc<AtomicBool>,
}

impl Downloader {
    fn new(dir: PathBuf, origins: Origins, stop: Arc<AtomicBool>) -> Self {
        let origin = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        Self {
            dir,
            cards: origin(origins.cards),
            backs: origin(origins.backs),
            agent: agent(),
            last: None,
            started: 0,
            stop,
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Fetches each job in turn until the queue closes or the cache drops. Returning drops the
    /// jobs still queued, whose requesters then see the queue stopped.
    fn run(mut self, queue: &mpsc::Receiver<Job>) {
        for job in queue {
            if self.stopped() {
                return;
            }
            // The requester may have given up; nothing else needs the answer.
            let _ = job.reply.send(self.fetch(&job.image));
        }
    }

    fn fetch(&mut self, image: &Image) -> Result<PathBuf, ArtError> {
        let file = image.file(&self.dir);
        // An earlier job in the queue may have downloaded it already.
        if file.is_file() {
            return Ok(file);
        }
        let origin = match image.host {
            Host::Cards => self.cards.clone(),
            Host::Backs => self.backs.clone(),
        };
        let Some(origin) = origin else {
            return Err(ArtError::Download("this host is nowhere".into()));
        };
        if let Some(wait) = self
            .last
            .and_then(|t| (t + INTERVAL).checked_duration_since(Instant::now()))
        {
            thread::sleep(wait);
        }
        let bytes = self.download(&origin, image);
        self.last = Some(Instant::now());
        let bytes = bytes.map_err(|e| ArtError::Download(e.to_string()))?;
        write_atomically(&file, &bytes).map_err(ArtError::Io)?;
        Ok(file)
    }

    /// The image's bytes, read a chunk at a time so that a drop of the cache abandons the
    /// download between two chunks.
    fn download(&mut self, origin: &str, image: &Image) -> Result<Vec<u8>, ureq::Error> {
        self.started += 1;
        let mut response = self
            .agent
            .get(format!("{origin}{}", image.remote))
            .header("Accept", "image/jpeg,image/*")
            .call()?;
        let mut reader = response.body_mut().with_config().limit(MAX_BYTES).reader();
        let mut bytes = Vec::new();
        let mut chunk = vec![0; CHUNK];
        loop {
            if self.stopped() {
                return Err(ureq::Error::Io(io::Error::other("the cache was dropped")));
            }
            match reader.read(&mut chunk) {
                Ok(0) => return Ok(bytes),
                Ok(n) => bytes.extend_from_slice(&chunk[..n]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(ureq::Error::Io(error)),
            }
        }
    }
}

/// Writes beside the target, then renames over it, so a reader never sees half an image.
fn write_atomically(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = file.parent().expect("an image file has a directory");
    fs::create_dir_all(dir)?;
    let mut partial = file.as_os_str().to_owned();
    partial.push(format!(".{}.part", std::process::id()));
    let partial = PathBuf::from(partial);
    fs::write(&partial, bytes)?;
    fs::rename(&partial, file).inspect_err(|_| {
        let _ = fs::remove_file(&partial);
    })
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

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
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for (status, body) in answers {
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
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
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
        let path = std::env::temp_dir().join(format!("beryl-art-{}-{n}", std::process::id()));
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
            Some(concat!("ProjectBeryl/", env!("CARGO_PKG_VERSION")))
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
    fn a_failed_download_answers_an_error_and_caches_nothing() {
        let (_dir, dir) = cache_dir();
        let (origin, requests) = stub(vec![(404, b"missing")]);
        let cache = ArtCache::new(dir.clone(), both(&origin));

        assert!(matches!(cache.get(&path(ID)), Err(ArtError::Download(_))));
        assert!(requests.recv().is_ok());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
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
    fn nowhere_fails_at_once_without_a_connection() {
        let (_dir, dir) = cache_dir();
        let image = Image::parse(&path(ID)).unwrap();
        let card_back = Image::parse(&format!("/backs{}", back(ID))).unwrap();
        let mut downloader = Downloader::new(dir.clone(), Origins::NOWHERE, Arc::default());

        assert!(matches!(
            downloader.fetch(&image),
            Err(ArtError::Download(_))
        ));
        assert!(matches!(
            downloader.fetch(&card_back),
            Err(ArtError::Download(_))
        ));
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
}
