//! Card images from Scryfall, kept in a disk cache and downloaded through one queue.
//!
//! A card's record (`vellum_session::card_records`) gives each face's image URLs on Scryfall's
//! image host, such as `https://cards.scryfall.io/art_crop/front/a/b/ab12….jpg`, and the
//! card back's on its card back host, `https://backs.scryfall.io/large/0/a/0aee….jpg`. A client
//! asks for the same path, a back's under `/backs`. A hit is read from the cache; a miss
//! goes to a single download queue that fetches one image at a time, at least
//! [`INTERVAL`] apart, as Scryfall's API guidelines ask (<https://scryfall.com/docs/api>), and
//! writes it to the cache atomically.
//!
//! A request is answered once, when its job ends: with the file when a try succeeds, or with
//! an [`ArtError`] when the image is missing or cannot be had. A try that fails for a reason
//! that may pass (the network, a 5xx or a 408) is tried again after a delay that doubles from
//! one second to five minutes, and then every five minutes for as long as the cache lives;
//! the jobs behind it are served meanwhile. A 429 pauses the whole queue for its
//! `Retry-After`. A 404 or 410 is remembered for a week, in `missing.json` in the cache's
//! directory, and a request for that image answers [`ArtError::Missing`] at once. After every
//! answer the cache raises its [`Signal`], so that one thread can wait for many answers.
//! [`ArtCache::get`] does not wait for retries: it answers the first failure.
//!
//! Dropping the cache stops its download thread and waits for it. A download under way is
//! abandoned between two chunks of its body, and each read of the network waits at most
//! [`READ_TIMEOUT`], so the drop returns within about that long.

mod cache_file;
mod clock;
mod download;
mod missing;
#[cfg(test)]
mod tests;

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use vellum_threads::{Handle, spawn_named};

pub use crate::cache_file::{report_cache_error, set_cache_error_handler, touch};
use crate::clock::{Clock, System};
use crate::download::{Downloader, Job};
pub use crate::download::{LEFTOVER_AGE, remove_leftovers};
use crate::missing::Missing;

/// Scryfall's hosts for card images and for card backs.
pub const SCRYFALL: Origins<'static> = Origins {
    cards: "https://cards.scryfall.io",
    backs: "https://backs.scryfall.io",
};
/// The path prefix under which the UI asks for a card back.
const BACKS: &str = "/backs";
/// The least time between two downloads.
pub const INTERVAL: Duration = Duration::from_millis(100);
/// The longest one read of the network may wait for data, which bounds how long dropping the
/// cache waits for a download under way. A transfer that stalls for longer fails and is tried
/// again.
pub const READ_TIMEOUT: Duration = vellum_net::Limits::IMAGES.read;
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

/// Whether `path` is the path of one of Scryfall's images, as the client asks for it: a card's
/// `/<version>/<side>/<id[0]>/<id[1]>/<id>.jpg`, or a card back's under `/backs`. This is the
/// check the download queue makes before it fetches anything.
#[must_use]
pub fn is_image_path(path: &str) -> bool {
    Image::parse(path).is_some()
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
    /// Scryfall answered 404 or 410 for the image within the last week.
    Missing,
    Download(String),
    Io(io::Error),
}

impl fmt::Display for ArtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAnImage => write!(f, "not a card image path"),
            Self::Missing => write!(f, "Scryfall has no such image"),
            Self::Download(e) => write!(f, "download failed: {e}"),
            Self::Io(e) => write!(f, "cache: {e}"),
        }
    }
}

/// A count that rises each time it is raised, which a thread can wait to see rise. The art
/// cache raises its own after every answer it sends; other threads that hand work to the same
/// waiter may raise it too.
#[derive(Debug, Default)]
pub struct Signal {
    count: Mutex<u64>,
    raised: Condvar,
}

impl Signal {
    fn lock(&self) -> MutexGuard<'_, u64> {
        self.count.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Raises the count and wakes every thread waiting on it.
    pub fn raise(&self) {
        let mut count = self.lock();
        *count = count.wrapping_add(1);
        self.raised.notify_all();
    }

    /// The count now. Read it before looking at what the waiter waits for, then pass it to
    /// [`Signal::wait_past`], so that a raise in between is not missed.
    pub fn count(&self) -> u64 {
        *self.lock()
    }

    /// Blocks until the count differs from `seen`, and returns the count then.
    pub fn wait_past(&self, seen: u64) -> u64 {
        let mut count = self.lock();
        while *count == seen {
            count = self
                .raised
                .wait(count)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *count
    }
}

/// The cache and its download queue, whose thread ends when the cache drops.
pub struct ArtCache {
    dir: PathBuf,
    clock: Arc<dyn Clock>,
    /// The images Scryfall said it does not have, shared with the download thread.
    missing: Arc<Mutex<Missing>>,
    answered: Arc<Signal>,
    /// `None` only while the cache drops.
    jobs: Option<mpsc::Sender<Job>>,
    /// Raised when the cache drops, so that the thread abandons a download under way and the
    /// jobs still queued.
    stop: Arc<AtomicBool>,
    thread: Option<Handle<()>>,
}

impl ArtCache {
    /// A cache in `dir` that downloads misses from `origins`, within the image downloader's
    /// registered limits.
    pub fn new(dir: PathBuf, origins: Origins) -> Self {
        Self::with_limits(dir, origins, vellum_net::Limits::IMAGES)
    }

    /// A cache whose downloads wait on the network at most as long as `limits` says, so that a
    /// test can pass short limits and an address that does not answer.
    pub fn with_limits(dir: PathBuf, origins: Origins, limits: vellum_net::Limits) -> Self {
        Self::with_clock(dir, origins, limits, Arc::new(System))
    }

    fn with_clock(
        dir: PathBuf,
        origins: Origins,
        limits: vellum_net::Limits,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let (jobs, queue) = mpsc::channel();
        let downloader = Downloader::new(dir.clone(), origins, limits, Arc::clone(&clock));
        let missing = Arc::clone(&downloader.missing);
        let answered = Arc::clone(&downloader.answered);
        let stop = Arc::clone(&downloader.stop);
        let thread = spawn_named("vellum-art", move || downloader.run(&queue));
        Self {
            dir,
            clock,
            missing,
            answered,
            jobs: Some(jobs),
            stop,
            thread: Some(thread),
        }
    }

    /// The signal raised after the download thread sends any answer.
    pub fn answered(&self) -> &Arc<Signal> {
        &self.answered
    }

    /// The cached file for the image at `path` if it is there now, or else a receiver that
    /// gets the file's path when the queue has downloaded it, or the error that ended its job.
    /// A failure that may pass is tried again until the cache drops.
    pub fn request(&self, path: &str) -> Result<Fetch, ArtError> {
        self.queue(path, true)
    }

    /// Removes a cached image, accepting an already absent file.
    pub fn discard(&self, path: &str) -> Result<(), ArtError> {
        let image = Image::parse(path).ok_or(ArtError::NotAnImage)?;
        match fs::remove_file(image.file(&self.dir)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(ArtError::Io(error)),
        }
    }

    /// The image at `path`, from the cache or, on a miss, downloaded. Blocks until it has it,
    /// and answers the first download failure.
    pub fn get(&self, path: &str) -> Result<Vec<u8>, ArtError> {
        match fs::read(self.path_for_read(path)?) {
            // The cache can be trimmed after the queue has returned a path.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::read(self.path_for_read(path)?).map_err(ArtError::Io)
            }
            result => result.map_err(ArtError::Io),
        }
    }

    fn path_for_read(&self, path: &str) -> Result<PathBuf, ArtError> {
        match self.queue(path, false)? {
            Fetch::Cached(file) => Ok(file),
            Fetch::Queued(answer) => answer.recv().map_err(|_| stopped())?,
        }
    }

    fn queue(&self, path: &str, retry: bool) -> Result<Fetch, ArtError> {
        let image = Image::parse(path).ok_or(ArtError::NotAnImage)?;
        let file = image.file(&self.dir);
        if touch(&file) {
            return Ok(Fetch::Cached(file));
        }
        let unix = self.clock.unix();
        if missing::lock(&self.missing).contains(&image.path, unix) {
            return Err(ArtError::Missing);
        }
        let (reply, answer) = mpsc::sync_channel(1);
        self.jobs
            .as_ref()
            .ok_or_else(stopped)?
            .send(Job {
                image,
                reply,
                retry,
            })
            .map_err(|_| stopped())?;
        Ok(Fetch::Queued(answer))
    }
}

impl Drop for ArtCache {
    /// Stops the download thread and waits for it. A request still queued or waiting for its
    /// next try is answered by its receiver closing, which [`ArtCache::get`] reports as the
    /// queue having stopped.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.answered.raise();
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
