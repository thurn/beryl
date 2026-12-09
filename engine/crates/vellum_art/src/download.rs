//! The download thread: one image at a time, at least [`INTERVAL`] apart, with tries that
//! failed for a reason that may pass kept aside until their delay is up.

use std::collections::VecDeque;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::clock::Clock;
use crate::missing::{self, Missing};
use vellum_net::Limits;

use crate::{ArtError, Host, INTERVAL, Image, Origins, Signal, touch};

/// Scryfall's images are a few hundred kilobytes; anything far larger is not one.
const MAX_BYTES: u64 = 8 << 20;
/// How much of a body is read between two looks at the stop flag.
const CHUNK: usize = 16 << 10;
/// The delay after a job's first failed try, which doubles with each failure after it.
pub(crate) const FIRST_DELAY: Duration = Duration::from_secs(1);
/// The longest delay between two tries of one job.
pub(crate) const MAX_DELAY: Duration = Duration::from_mins(5);
/// How long a 429 pauses the queue when its `Retry-After` cannot be read.
pub(crate) const BUSY_DELAY: Duration = Duration::from_secs(60);
/// The longest a 429's `Retry-After` may pause the queue.
const MAX_BUSY_DELAY: Duration = Duration::from_hours(1);

/// A request for one image, answered once on `reply` when the job ends.
pub(crate) struct Job {
    pub(crate) image: Image,
    pub(crate) reply: mpsc::SyncSender<Result<PathBuf, ArtError>>,
    /// Whether a failure that may pass is tried again rather than answered.
    pub(crate) retry: bool,
}

/// A job whose last try failed, waiting for its next.
struct Waiting {
    job: Job,
    /// How many tries have failed for a reason that may pass.
    failures: u32,
    not_before: Instant,
}

/// Why a try did not give the image.
enum Failure {
    /// Scryfall has no such image (404 or 410).
    Missing,
    /// It may pass: the network, a 5xx, a 408 or a body cut short.
    Again(String),
    /// Scryfall asked the client to slow down (429) for this long.
    Busy(Duration),
    /// Trying again would not help.
    Final(String),
}

/// The TLS the downloads use: the system's, except on Android (Cargo.toml).
#[cfg(not(target_os = "android"))]
const TLS: ureq::tls::TlsProvider = ureq::tls::TlsProvider::NativeTls;
#[cfg(target_os = "android")]
const TLS: ureq::tls::TlsProvider = ureq::tls::TlsProvider::Rustls;

/// The HTTP client, bounded by `limits` (`vellum_net::Limits::IMAGES` in a build). An HTTP
/// status is an answer here, not an error, so that a 429's `Retry-After` can be read.
pub(crate) fn agent(limits: Limits) -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(format!("ProjectVellum/{}", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(limits.total))
        .timeout_connect(Some(limits.connect))
        .timeout_per_read(Some(limits.read))
        .http_status_as_error(false)
        .tls_config(ureq::tls::TlsConfig::builder().provider(TLS).build())
        .build()
        .into()
}

pub(crate) struct Downloader {
    dir: PathBuf,
    /// Each host's origin, or `None` for a host that is nowhere.
    cards: Option<String>,
    backs: Option<String>,
    agent: ureq::Agent,
    clock: Arc<dyn Clock>,
    pub(crate) missing: Arc<Mutex<Missing>>,
    /// Raised after every answer.
    pub(crate) answered: Arc<Signal>,
    /// Raised when the cache drops.
    pub(crate) stop: Arc<AtomicBool>,
    /// Jobs not tried yet, in the order they came.
    fresh: VecDeque<Job>,
    /// Jobs whose last try failed.
    retries: Vec<Waiting>,
    /// Until when a 429 paused the queue.
    paused_until: Option<Instant>,
    /// When the last download ended.
    pub(crate) last: Option<Instant>,
    /// How many downloads it has started, each of which opens a connection.
    pub(crate) started: usize,
}

impl Downloader {
    pub(crate) fn new(
        dir: PathBuf,
        origins: Origins,
        limits: Limits,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let origin = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        let missing = Missing::load(&dir, clock.unix());
        Self {
            dir,
            cards: origin(origins.cards),
            backs: origin(origins.backs),
            agent: agent(limits),
            clock,
            missing: Arc::new(Mutex::new(missing)),
            answered: Arc::default(),
            stop: Arc::default(),
            fresh: VecDeque::new(),
            retries: Vec::new(),
            paused_until: None,
            last: None,
            started: 0,
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Serves jobs until the queue closes or the cache drops. Returning drops the jobs still
    /// queued or waiting, whose requesters then see the queue stopped.
    pub(crate) fn run(mut self, queue: &mpsc::Receiver<Job>) {
        loop {
            loop {
                match queue.try_recv() {
                    Ok(job) => self.accept(job),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            if self.stopped() {
                return;
            }
            if self.step() {
                continue;
            }
            let received = match self.wait() {
                None => queue.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(wait) => queue.recv_timeout(wait),
            };
            match received {
                Ok(job) => self.accept(job),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Answers a job at once when it needs no download, or else queues it.
    pub(crate) fn accept(&mut self, job: Job) {
        match self.local(&job.image) {
            Some(answer) => self.answer(job, answer),
            None => self.fresh.push_back(job),
        }
    }

    /// Tries the next job that is due, if one is. A job never tried comes before one whose
    /// try failed, so that an image waiting to be tried again does not hold the others.
    pub(crate) fn step(&mut self) -> bool {
        let now = self.clock.now();
        if self.gate().is_some_and(|gate| now < gate) {
            return false;
        }
        if let Some(job) = self.fresh.pop_front() {
            self.attempt(job, 0);
            return true;
        }
        let due = self
            .retries
            .iter()
            .enumerate()
            .filter(|(_, waiting)| waiting.not_before <= now)
            .min_by_key(|(_, waiting)| waiting.not_before)
            .map(|(i, _)| i);
        let Some(i) = due else {
            return false;
        };
        let Waiting { job, failures, .. } = self.retries.swap_remove(i);
        self.attempt(job, failures);
        true
    }

    /// How long until a job is due, or `None` when no job is queued or waiting.
    pub(crate) fn wait(&self) -> Option<Duration> {
        let earliest = if self.fresh.is_empty() {
            self.retries
                .iter()
                .map(|waiting| waiting.not_before)
                .min()?
        } else {
            self.clock.now()
        };
        let due = self.gate().map_or(earliest, |gate| gate.max(earliest));
        Some(due.saturating_duration_since(self.clock.now()))
    }

    /// The earliest time the next download may start: [`INTERVAL`] after the last, and not
    /// before a 429's pause ends.
    fn gate(&self) -> Option<Instant> {
        let spaced = self.last.map(|last| last + INTERVAL);
        spaced.max(self.paused_until)
    }

    /// The answer to a job that needs no download: the file when an earlier job downloaded it,
    /// [`ArtError::Missing`] when Scryfall said it has no such image, or a failure when its
    /// host is nowhere.
    fn local(&self, image: &Image) -> Option<Result<PathBuf, ArtError>> {
        let file = image.file(&self.dir);
        if touch(&file) {
            return Some(Ok(file));
        }
        if missing::lock(&self.missing).contains(&image.path, self.clock.unix()) {
            return Some(Err(ArtError::Missing));
        }
        self.origin(image.host)
            .is_none()
            .then(|| Err(ArtError::Download("this host is nowhere".into())))
    }

    fn origin(&self, host: Host) -> Option<&str> {
        match host {
            Host::Cards => self.cards.as_deref(),
            Host::Backs => self.backs.as_deref(),
        }
    }

    /// Tries `job` once, and answers it or keeps it to try again.
    fn attempt(&mut self, job: Job, failures: u32) {
        if let Some(answer) = self.local(&job.image) {
            self.answer(job, answer);
            return;
        }
        let Some(origin) = self.origin(job.image.host).map(str::to_owned) else {
            return;
        };
        let result = self.download(&origin, &job.image);
        let now = self.clock.now();
        self.last = Some(now);
        let file = job.image.file(&self.dir);
        let failure = match result {
            Ok(bytes) => {
                let written = write_atomically(&file, &bytes).map(|()| file);
                self.answer(job, written.map_err(ArtError::Io));
                return;
            }
            Err(failure) => failure,
        };
        let path = &job.image.path;
        match failure {
            Failure::Missing => {
                eprintln!("vellum_art: Scryfall has no image at {path}");
                missing::lock(&self.missing).remember(path, self.clock.unix());
                self.answer(job, Err(ArtError::Missing));
            }
            Failure::Final(e) => {
                eprintln!("vellum_art: could not download {path}: {e}");
                self.answer(job, Err(ArtError::Download(e)));
            }
            Failure::Again(e) if job.retry => {
                let delay = delay_after(failures);
                eprintln!("vellum_art: could not download {path}: {e}; trying again in {delay:?}");
                self.keep(job, failures + 1, now + delay);
            }
            Failure::Busy(wait) if job.retry => {
                eprintln!("vellum_art: Scryfall asked to wait {wait:?} before {path}");
                self.paused_until = Some(now + wait);
                self.keep(job, failures, now + wait);
            }
            Failure::Again(e) => self.answer(job, Err(ArtError::Download(e))),
            Failure::Busy(wait) => {
                self.paused_until = Some(now + wait);
                self.answer(
                    job,
                    Err(ArtError::Download(format!("asked to wait {wait:?}"))),
                );
            }
        }
    }

    fn keep(&mut self, job: Job, failures: u32, not_before: Instant) {
        self.retries.push(Waiting {
            job,
            failures,
            not_before,
        });
    }

    /// Ends `job` with `answer`.
    fn answer(&self, job: Job, answer: Result<PathBuf, ArtError>) {
        let Job { reply, .. } = job;
        // The requester may have given up; nothing else needs the answer.
        let _ = reply.send(answer);
        self.answered.raise();
    }

    /// The image's bytes, read a chunk at a time so that a drop of the cache abandons the
    /// download between two chunks.
    fn download(&mut self, origin: &str, image: &Image) -> Result<Vec<u8>, Failure> {
        self.started += 1;
        let mut response = self
            .agent
            .get(format!("{origin}{}", image.remote))
            .header("Accept", "image/jpeg,image/*")
            .call()
            .map_err(|e| Failure::Again(e.to_string()))?;
        let status = response.status().as_u16();
        match status {
            200..=299 => {}
            404 | 410 => return Err(Failure::Missing),
            429 => {
                let header = response.headers().get("retry-after");
                let text = header.and_then(|value| value.to_str().ok());
                return Err(Failure::Busy(retry_after(text, self.clock.unix())));
            }
            408 | 500..=599 => return Err(Failure::Again(format!("HTTP {status}"))),
            _ => return Err(Failure::Final(format!("HTTP {status}"))),
        }
        let mut reader = response.body_mut().with_config().limit(MAX_BYTES).reader();
        let mut bytes = Vec::new();
        let mut chunk = vec![0; CHUNK];
        loop {
            if self.stopped() {
                return Err(Failure::Final("the cache was dropped".into()));
            }
            match reader.read(&mut chunk) {
                Ok(0) => return Ok(bytes),
                Ok(n) => bytes.extend_from_slice(&chunk[..n]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => {
                    return Err(match ureq::Error::from(error) {
                        e @ ureq::Error::BodyExceedsLimit(_) => Failure::Final(e.to_string()),
                        e => Failure::Again(e.to_string()),
                    });
                }
            }
        }
    }
}

/// The delay before the next try of a job whose tries have failed `failures` times before
/// this one: one second, doubling, up to [`MAX_DELAY`].
pub(crate) fn delay_after(failures: u32) -> Duration {
    FIRST_DELAY
        .checked_mul(1 << failures.min(31))
        .map_or(MAX_DELAY, |delay| delay.min(MAX_DELAY))
}

/// How long a 429 asks the client to wait: its `Retry-After` in seconds or as an HTTP date
/// (RFC 9110 §10.2.3), up to [`MAX_BUSY_DELAY`], or else [`BUSY_DELAY`].
pub(crate) fn retry_after(value: Option<&str>, unix: u64) -> Duration {
    let Some(value) = value.map(str::trim) else {
        return BUSY_DELAY;
    };
    let wait = match value.parse::<u64>() {
        Ok(seconds) => Some(Duration::from_secs(seconds)),
        Err(_) => http_date(value).map(|at| Duration::from_secs(at.saturating_sub(unix))),
    };
    wait.map_or(BUSY_DELAY, |wait| wait.min(MAX_BUSY_DELAY))
}

/// The Unix time of an IMF-fixdate, `Sun, 06 Nov 1994 08:49:37 GMT`, the form RFC 9110
/// §5.6.7 says a sender must use.
fn http_date(text: &str) -> Option<u64> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let parts: Vec<&str> = text.split_whitespace().collect();
    let [_, day, month, year, time, "GMT"] = parts[..] else {
        return None;
    };
    let day: u64 = day.parse().ok()?;
    let month = MONTHS.iter().position(|m| *m == month)? as u64 + 1;
    let year: u64 = year.parse().ok()?;
    let mut clock = time.split(':').map(|part| part.parse::<u64>().ok());
    let (hour, minute, second) = (clock.next()??, clock.next()??, clock.next()??);
    if year < 1970 || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    // Days from the epoch to the date, by Howard Hinnant's `days_from_civil`.
    let (y, m) = if month <= 2 {
        (year - 1, month + 9)
    } else {
        (year, month - 3)
    };
    let era = y / 400;
    let year_of_era = y % 400;
    let day_of_year = (153 * m + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = (era * 146_097 + day_of_era).checked_sub(719_468)?;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Writes beside the target, then renames over it, so a reader never sees half a file.
pub(crate) fn write_atomically(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = file
        .parent()
        .ok_or_else(|| io::Error::other("a cache file has a directory"))?;
    fs::create_dir_all(dir)?;
    let mut partial = file.as_os_str().to_owned();
    partial.push(format!(".{}.part", std::process::id()));
    let partial = PathBuf::from(partial);
    fs::write(&partial, bytes)?;
    fs::rename(&partial, file).inspect_err(|_| {
        let _ = fs::remove_file(&partial);
    })
}

/// How old a temporary file must be before [`remove_leftovers`] takes it for the leftover of a
/// crashed write: a write that is still going on is never that old.
pub const LEFTOVER_AGE: std::time::Duration = std::time::Duration::from_hours(24);

/// Removes the temporary files that [`write_atomically`] leaves when the process ends during a
/// write (`<file>.<pid>.part`, or a `.partial` file) from the scan cache `dir` and every folder
/// in it, when they are older than [`LEFTOVER_AGE`] at `now`. Returns how many it removed.
pub fn remove_leftovers(dir: &Path, now: std::time::SystemTime) -> usize {
    if !fs::symlink_metadata(dir).is_ok_and(|metadata| metadata.is_dir()) {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            removed += remove_leftovers(&path, now);
            continue;
        }
        let temporary = matches!(
            path.extension().and_then(|extension| extension.to_str()),
            Some("part" | "partial")
        );
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|modified| {
                now.duration_since(modified)
                    .is_ok_and(|age| age >= LEFTOVER_AGE)
            });
        if temporary && old && fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}
