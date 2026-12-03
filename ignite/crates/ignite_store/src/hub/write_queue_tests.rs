use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::*;

#[test]
fn the_waiter_that_came_first_goes_first_and_the_next_follows_when_it_leaves() {
    let now = Instant::now();
    let mut queue = Queue::new();
    let first = queue.join(now);
    let second = queue.join(now);
    assert!(queue.first(first, now));
    assert!(!queue.first(second, now));
    queue.leave(first);
    assert!(queue.first(second, now));
}

#[test]
fn a_waiter_that_stopped_asking_is_forgotten_by_the_one_behind_it() {
    let start = Instant::now();
    let mut queue = Queue::new();
    let gone = queue.join(start);
    let waiting = queue.join(start);
    let later = start + STALE / 2;
    assert!(!queue.first(waiting, later), "still within the window");
    assert!(queue.first(waiting, start + STALE));
    assert!(
        queue.first(gone, start + STALE),
        "a forgotten waiter that asks again was ahead, so it goes back to the front"
    );
}

#[test]
fn a_waiter_behind_does_not_make_the_first_one_stale() {
    let start = Instant::now();
    let mut queue = Queue::new();
    let first = queue.join(start);
    let behind = queue.join(start);
    let later = start + STALE * 2;
    assert!(
        queue.first(first, later),
        "only waiters ahead are forgotten"
    );
    assert!(!queue.first(behind, later));
}

fn database(name: &str) -> PathBuf {
    let dir = ignite_core::test_files::temp_dir().join(format!("ignite-write-queue-{name}"));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hub.db");
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
    path
}

/// Waits, without sleeping, until `n` writers are queued.
fn until_waiting(n: usize) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while waiting() < n {
        assert!(Instant::now() < deadline, "{n} writers never queued");
        std::thread::yield_now();
    }
}

#[test]
fn writers_that_waited_for_the_lock_write_in_the_order_they_started_waiting() {
    let path = database("order");
    let holder = crate::hub::open(&path).unwrap();
    holder
        .execute_batch("CREATE TABLE writes (writer TEXT NOT NULL);")
        .unwrap();
    holder.execute_batch("BEGIN IMMEDIATE;").unwrap();

    let writer = |name: &'static str| {
        let path = path.clone();
        std::thread::spawn(move || {
            let conn = crate::hub::open(&path).unwrap();
            conn.execute("INSERT INTO writes (writer) VALUES (?1)", [name])
                .unwrap();
        })
    };
    let earlier = writer("earlier");
    until_waiting(1);
    let later = writer("later");
    until_waiting(2);
    holder.execute_batch("COMMIT;").unwrap();
    earlier.join().unwrap();
    later.join().unwrap();

    let mut select = holder
        .prepare("SELECT writer FROM writes ORDER BY rowid")
        .unwrap();
    let order: Vec<String> = select
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(order, ["earlier", "later"]);
    assert_eq!(waiting(), 0, "both left the queue when they committed");
}

/// A writer that had to wait reports the wait once, so the hub's slow-request log can tell it
/// from the writer that held the lock, which reports none.
#[test]
fn a_writer_that_waited_reports_its_wait_once() {
    let path = database("waited");
    let holder = crate::hub::open(&path).unwrap();
    holder
        .execute_batch("CREATE TABLE writes (writer TEXT NOT NULL);")
        .unwrap();
    assert_eq!(super::take_waited(), Duration::ZERO);
    holder.execute_batch("BEGIN IMMEDIATE;").unwrap();
    let waiter = {
        let path = path.clone();
        std::thread::spawn(move || {
            let conn = crate::hub::open(&path).unwrap();
            conn.execute("INSERT INTO writes (writer) VALUES ('waiter')", [])
                .unwrap();
            (super::take_waited(), super::take_waited())
        })
    };
    until_waiting(1);
    holder.execute_batch("COMMIT;").unwrap();
    let (first, second) = waiter.join().unwrap();
    assert!(first > Duration::ZERO);
    assert_eq!(second, Duration::ZERO);
    assert_eq!(
        super::take_waited(),
        Duration::ZERO,
        "the holder never waited"
    );
}
