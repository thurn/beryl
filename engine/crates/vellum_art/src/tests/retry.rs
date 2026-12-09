//! The download thread's scheduler driven a step at a time on a clock the test sets, so that
//! no test sleeps through a delay.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::{ID, OTHER, both, cache_dir, path, stub, stub_with};
use vellum_net::Limits;

use crate::clock::Clock;
use crate::download::{BUSY_DELAY, Downloader, Job, MAX_DELAY, delay_after, retry_after};
use crate::missing::MISSING_FOR;
use crate::{ArtError, INTERVAL, Image};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

/// A clock that moves only when the test moves it.
struct Fake {
    start: Instant,
    unix: u64,
    elapsed: Mutex<Duration>,
}

impl Fake {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            start: Instant::now(),
            unix: 1_764_547_200,
            elapsed: Mutex::default(),
        })
    }

    fn advance(&self, by: Duration) {
        *self.elapsed.lock().unwrap() += by;
    }
}

impl Clock for Fake {
    fn now(&self) -> Instant {
        self.start + *self.elapsed.lock().unwrap()
    }

    fn unix(&self) -> u64 {
        self.unix + self.elapsed.lock().unwrap().as_secs()
    }
}

type Answer = mpsc::Receiver<Result<PathBuf, ArtError>>;

/// A job for the image at `path` that is tried again when it fails, and where its answer
/// arrives.
pub(super) fn job(path: &str) -> (Job, Answer) {
    let (reply, answer) = mpsc::sync_channel(1);
    let job = Job {
        image: Image::parse(path).unwrap(),
        reply,
        retry: true,
    };
    (job, answer)
}

fn downloader(dir: &Path, origin: &str, clock: &Arc<Fake>) -> Downloader {
    let clock: Arc<dyn Clock> = clock.clone();
    Downloader::new(dir.to_owned(), both(origin), Limits::IMAGES, clock)
}

/// Moves the clock to when the next job is due, tries it, and says how far the clock moved.
fn next(downloader: &mut Downloader, clock: &Fake) -> Duration {
    let wait = downloader.wait().expect("a job is queued or waiting");
    clock.advance(wait);
    assert!(downloader.step(), "a job was due");
    wait
}

#[test]
fn the_delay_doubles_from_one_second_to_five_minutes() {
    let delays: Vec<u64> = (0..11).map(|n| delay_after(n).as_secs()).collect();
    assert_eq!(delays, [1, 2, 4, 8, 16, 32, 64, 128, 256, 300, 300]);
    assert_eq!(delay_after(u32::MAX), MAX_DELAY);
}

#[test]
fn a_server_error_is_tried_again_after_a_doubling_delay() {
    let (_dir, dir) = cache_dir();
    let (origin, requests) = stub(vec![(500, b"x"), (503, b"x"), (200, b"image")]);
    let clock = Fake::new();
    let mut downloader = downloader(&dir, &origin, &clock);
    let (job, answer) = job(&path(ID));
    downloader.accept(job);

    assert_eq!(next(&mut downloader, &clock), Duration::ZERO);
    assert!(
        answer.try_recv().is_err(),
        "a failure that may pass is not answered"
    );
    assert_eq!(next(&mut downloader, &clock), Duration::from_secs(1));
    assert!(answer.try_recv().is_err());
    assert_eq!(next(&mut downloader, &clock), Duration::from_secs(2));

    let file = answer.try_recv().unwrap().unwrap();
    assert_eq!(fs::read(file).unwrap(), b"image");
    assert_eq!(requests.iter().take(3).count(), 3);
    assert_eq!(downloader.wait(), None, "nothing is left waiting");
}

#[test]
fn a_body_cut_short_is_an_error_and_is_tried_again() {
    let (_dir, dir) = cache_dir();
    let (origin, _requests) = stub_with(vec![
        (200, "Content-Length: 100\r\n", b"short"),
        (200, "", b"image"),
    ]);
    let clock = Fake::new();
    let mut downloader = downloader(&dir, &origin, &clock);
    let (job, answer) = job(&path(ID));
    downloader.accept(job);

    next(&mut downloader, &clock);
    assert!(answer.try_recv().is_err());
    assert!(
        !dir.join(&path(ID)[1..]).exists(),
        "half an image is not cached"
    );
    assert_eq!(next(&mut downloader, &clock), Duration::from_secs(1));
    assert_eq!(
        fs::read(answer.try_recv().unwrap().unwrap()).unwrap(),
        b"image"
    );
}

#[test]
fn a_429_pauses_the_whole_queue_for_its_retry_after() {
    let (_dir, dir) = cache_dir();
    let (origin, requests) = stub_with(vec![
        (429, "Retry-After: 7\r\n", b""),
        (200, "", b"other"),
        (200, "", b"image"),
    ]);
    let clock = Fake::new();
    let mut downloader = downloader(&dir, &origin, &clock);
    let (first, first_answer) = job(&path(ID));
    let (second, second_answer) = job(&path(OTHER));
    downloader.accept(first);
    downloader.accept(second);

    next(&mut downloader, &clock);
    assert_eq!(
        requests.recv().unwrap().line,
        format!("GET {} HTTP/1.1", path(ID))
    );
    // The other image, never tried, waits for the pause too.
    assert_eq!(next(&mut downloader, &clock), Duration::from_secs(7));
    assert_eq!(
        fs::read(second_answer.try_recv().unwrap().unwrap()).unwrap(),
        b"other"
    );
    assert_eq!(next(&mut downloader, &clock), INTERVAL);
    assert_eq!(
        fs::read(first_answer.try_recv().unwrap().unwrap()).unwrap(),
        b"image"
    );
}

#[test]
fn retry_after_is_read_as_seconds_or_a_date() {
    let unix = 784_111_777 - 30;
    assert_eq!(retry_after(Some("7"), unix), Duration::from_secs(7));
    assert_eq!(
        retry_after(Some("Sun, 06 Nov 1994 08:49:37 GMT"), unix),
        Duration::from_secs(30)
    );
    assert_eq!(retry_after(Some("soon"), unix), BUSY_DELAY);
    assert_eq!(retry_after(None, unix), BUSY_DELAY);
}

#[test]
fn a_retrying_image_does_not_hold_another() {
    let (_dir, dir) = cache_dir();
    let (origin, requests) = stub(vec![(500, b"x"), (200, b"other")]);
    let clock = Fake::new();
    let mut downloader = downloader(&dir, &origin, &clock);
    let (first, first_answer) = job(&path(ID));
    let (second, second_answer) = job(&path(OTHER));
    downloader.accept(first);
    downloader.accept(second);

    next(&mut downloader, &clock);
    assert_eq!(
        next(&mut downloader, &clock),
        INTERVAL,
        "only the spacing came between"
    );
    assert_eq!(
        fs::read(second_answer.try_recv().unwrap().unwrap()).unwrap(),
        b"other"
    );
    assert!(
        first_answer.try_recv().is_err(),
        "the failed image still waits"
    );
    let lines: Vec<String> = requests.iter().take(2).map(|r| r.line).collect();
    assert_eq!(
        lines,
        [
            format!("GET {} HTTP/1.1", path(ID)),
            format!("GET {} HTTP/1.1", path(OTHER))
        ]
    );
}

#[test]
fn a_missing_image_is_not_asked_for_again_for_a_week() {
    let (_dir, dir) = cache_dir();
    let (origin, requests) = stub(vec![(404, b"missing"), (200, b"image")]);
    let clock = Fake::new();
    let mut first_run = downloader(&dir, &origin, &clock);
    let (job_1, answer) = job(&path(ID));
    first_run.accept(job_1);
    next(&mut first_run, &clock);
    assert!(matches!(answer.try_recv(), Ok(Err(ArtError::Missing))));
    assert!(requests.recv().is_ok());

    // Within the run.
    let (job_2, answer) = job(&path(ID));
    first_run.accept(job_2);
    assert!(matches!(answer.try_recv(), Ok(Err(ArtError::Missing))));
    assert_eq!(first_run.started, 1);
    drop(first_run);

    // After a restart within the week.
    clock.advance(Duration::from_secs(MISSING_FOR - 1));
    let mut second_run = downloader(&dir, &origin, &clock);
    let (job_3, answer) = job(&path(ID));
    second_run.accept(job_3);
    assert!(matches!(answer.try_recv(), Ok(Err(ArtError::Missing))));
    assert_eq!(second_run.started, 0);
    drop(second_run);

    // A week after the answer, it is asked for again.
    clock.advance(Duration::from_secs(1));
    let mut third_run = downloader(&dir, &origin, &clock);
    let (job_4, answer) = job(&path(ID));
    third_run.accept(job_4);
    next(&mut third_run, &clock);
    assert_eq!(
        fs::read(answer.try_recv().unwrap().unwrap()).unwrap(),
        b"image"
    );
    assert!(requests.recv().is_ok());
}

#[test]
fn an_unreadable_missing_list_is_moved_aside() {
    let (_dir, dir) = cache_dir();
    fs::write(dir.join("missing.json"), "not a list").unwrap();
    let clock = Fake::new();

    let _downloader = downloader(&dir, "", &clock);

    assert!(!dir.join("missing.json").exists());
    assert_eq!(
        fs::read_to_string(dir.join("missing.json.unreadable")).unwrap(),
        "not a list"
    );
}
