//! The hub's backups: an hourly snapshot of the database and a daily export of the tickets, as
//! the ticket service made them.
//!
//! A snapshot is a directory named after its time (`2026-11-17T14-00-00.000Z`) holding a
//! compressed copy of the database without its caches and measurements ([`super::snapshot_copy`]
//! says which tables lose their rows, and why) and `manifest.json` with the time, feed position and database SHA-256.
//! The database is checked with `PRAGMA integrity_check` before compression. The directory is
//! published only after the archive decompresses to the same checksum. To restore a copy into a
//! scratch directory, run `zstd -d hub.sqlite.zst -o hub.sqlite` and compare that database's
//! SHA-256 with the manifest. The newest 6 snapshots are kept, plus the newest of each day for
//! 7 days. A 48 GiB budget drops extra hourly copies before daily copies and keeps the newest
//! snapshot. Older raw SQLite backups are compressed by upkeep and keep their manifests.
//! Every daemon's ticket mirror is the longer record. Before writing a backup, upkeep removes
//! staging directories that a restart left behind. A new snapshot must have room for both the
//! raw database and its archive while leaving space for live writers.
//!
//! An export is `exports/<day>.json.zst`: every ticket with its comments and history, as one
//! JSON document compressed with zstd. To read one, run `zstd -d <day>.json.zst`. The newest 7
//! are kept. Exports written before they were compressed are named `<day>.json`, and count
//! towards the 7 until they age out.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::json;
use sha2::{Digest, Sha256};

use ignite_core::protocol::tickets::TicketQuery;
use ignite_core::time::Timestamp;
use ignite_os::system::{DiskSpace, disk_space};
use ignite_store::hub::{feed, tickets};
use ignite_store::{Result, StoreError};

/// The file name of the database inside a snapshot.
pub const DATABASE: &str = "hub.sqlite";

/// The compressed database inside a completed snapshot.
pub(super) const ARCHIVE: &str = "hub.sqlite.zst";
const MANIFEST: &str = "manifest.json";
const SNAPSHOTS_KEPT: usize = 6;
const DAILY_DAYS: f64 = 7.0;
const SNAPSHOT_BUDGET_BYTES: u64 = 48 * 1024 * 1024 * 1024;
// The copy keeps a read transaction open while the hub's writers append to the WAL.
const LIVE_WRITE_HEADROOM_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const EXPORTS_KEPT: usize = 7;
/// An uncompressed export was 235 MB on 2026-12-03; zstd at this level writes about a tenth.
const EXPORT_LEVEL: i32 = 3;
const EXPORT_SUFFIX: &str = ".json.zst";
const OLD_EXPORT_SUFFIX: &str = ".json";

fn io_error(what: &str, error: &io::Error) -> StoreError {
    StoreError::Invalid(format!("{what}: {error}"))
}

/// The directory name of a snapshot taken at `at`.
fn snapshot_name(at: Timestamp) -> String {
    at.to_string().replace(':', "-")
}

/// The time a snapshot directory is named after, if the name is one.
fn snapshot_time(name: &str) -> Option<Timestamp> {
    let (day, time) = name.split_once('T')?;
    Timestamp::parse(&format!("{day}T{}", time.replace('-', ":"))).ok()
}

/// The completed snapshots in `dir`, newest first.
pub fn snapshots(dir: &Path) -> Result<Vec<(Timestamp, PathBuf)>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io_error("listing backups", &error)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| io_error("listing backups", &e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(at) = snapshot_time(&name).filter(|_| entry.path().is_dir()) {
            found.push((at, entry.path()));
        }
    }
    found.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    Ok(found)
}

/// Writes a snapshot of the database into `dir`, then removes the snapshots no longer kept.
/// Returns the new snapshot's directory.
pub fn snapshot(conn: &Connection, dir: &Path, now: Timestamp) -> Result<PathBuf> {
    remove_abandoned(dir)?;
    snapshot_with_space(conn, dir, now, &disk_space)
}

pub(super) fn snapshot_with_space(
    conn: &Connection,
    dir: &Path,
    now: Timestamp,
    measure: &impl Fn(&Path) -> io::Result<DiskSpace>,
) -> Result<PathBuf> {
    fs::create_dir_all(dir).map_err(|e| io_error("creating the backup directory", &e))?;
    // The pages of the kept tables estimate the copy, including pages in SQLite's WAL.
    let database_bytes = database_bytes(conn)?;
    let required = database_bytes
        .saturating_add(archive_bytes(database_bytes))
        .saturating_add(LIVE_WRITE_HEADROOM_BYTES);
    make_snapshot_space(dir, now, required, measure)?;

    let name = snapshot_name(now);
    let staging = dir.join(format!(".snapshot-{name}"));
    fs::create_dir(&staging).map_err(|e| io_error("creating a snapshot", &e))?;
    let destination = dir.join(&name);
    let published = write_snapshot(conn, &staging, now).and_then(|()| {
        fs::rename(&staging, &destination).map_err(|e| io_error("completing a snapshot", &e))
    });
    if let Err(error) = published {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }
    prune_snapshots(dir, now, SNAPSHOT_BUDGET_BYTES)?;
    Ok(destination)
}

/// The bytes a snapshot's database takes before compression: the pages of the tables it keeps.
fn database_bytes(conn: &Connection) -> Result<u64> {
    super::snapshot_copy::kept_bytes(conn)
}

fn archive_bytes(database_bytes: u64) -> u64 {
    // Allow 1% expansion plus one frame's overhead for the single zstd stream. Incompressible
    // input becomes raw blocks, and the encoder only flushes when it finishes the frame.
    database_bytes
        .saturating_add(database_bytes / 100)
        .saturating_add(128)
}

fn available_bytes(dir: &Path, measure: &impl Fn(&Path) -> io::Result<DiskSpace>) -> Result<u64> {
    measure(dir)
        .map(|space| space.available)
        .map_err(|e| io_error(&format!("measuring free space at {}", dir.display()), &e))
}

fn make_snapshot_space(
    dir: &Path,
    now: Timestamp,
    required: u64,
    measure: &impl Fn(&Path) -> io::Result<DiskSpace>,
) -> Result<()> {
    let mut available = available_bytes(dir, measure)?;
    if available >= required {
        return Ok(());
    }
    for (path, retention) in snapshot_retention(dir, now)? {
        if retention == Retention::Newest {
            break;
        }
        remove_old_snapshot(&path)?;
        // Filesystem snapshots and shared blocks can keep deleted bytes charged to the volume.
        available = available_bytes(dir, measure)?;
        if available >= required {
            return Ok(());
        }
    }
    Err(StoreError::Invalid(format!(
        "{SHORTFALL} at {}: {required} bytes required including live-write \
         headroom, {available} bytes available after pruning. Free disk space or move the backup \
         directory to a larger volume",
        dir.display()
    )))
}

/// How the error of a snapshot refused for space begins.
const SHORTFALL: &str = "cannot snapshot the hub database";

/// Whether `error` is a snapshot refused because the volume had too little space, which upkeep
/// answers by reclaiming space ([`super::reclaim`]).
pub(super) fn is_shortfall(error: &StoreError) -> bool {
    matches!(error, StoreError::Invalid(message) if message.starts_with(SHORTFALL))
}

fn write_snapshot(conn: &Connection, staging: &Path, now: Timestamp) -> Result<()> {
    let file = staging.join(DATABASE);
    // A consistent copy of the kept tables, written while other connections keep writing.
    super::snapshot_copy::write(conn, &file)?;
    let copy = Connection::open(&file)?;
    let integrity: String = copy.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if integrity != "ok" {
        return Err(StoreError::Invalid(format!(
            "the snapshot failed its integrity check: {integrity}"
        )));
    }
    let seq = feed::current(&copy)?;
    drop(copy);
    let digest =
        archive_database(staging, None).map_err(|e| io_error("compressing a snapshot", &e))?;
    let manifest = json!({ "timestamp": now.to_string(), "seq": seq.0, "sha256": digest });
    fs::write(staging.join(MANIFEST), format!("{manifest}\n"))
        .map_err(|e| io_error("writing a snapshot manifest", &e))
}

/// Upgrades raw snapshots independently so one damaged copy does not hold up the others.
pub(super) fn compress_existing(
    dir: &Path,
    measure: &impl Fn(&Path) -> io::Result<DiskSpace>,
) -> Result<()> {
    let mut first_error = None;
    for (_, path) in snapshots(dir)? {
        if let Err(error) = compress_existing_snapshot(&path, measure) {
            first_error.get_or_insert_with(|| {
                io_error(&format!("compressing snapshot {}", path.display()), &error)
            });
        }
    }
    first_error.map_or(Ok(()), Err)
}

fn compress_existing_snapshot(
    path: &Path,
    measure: &impl Fn(&Path) -> io::Result<DiskSpace>,
) -> io::Result<()> {
    let raw = match fs::metadata(path.join(DATABASE)) {
        Ok(raw) => raw,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let required = archive_bytes(raw.len()).saturating_add(LIVE_WRITE_HEADROOM_BYTES);
    if measure(path)?.available < required {
        return Ok(());
    }
    let manifest: serde_json::Value = serde_json::from_reader(File::open(path.join(MANIFEST))?)?;
    let expected = manifest["sha256"]
        .as_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing snapshot checksum"))?;
    archive_database(path, Some(expected)).map(|_| ())
}

/// Publishes the archive before removing the raw database. The raw file survives a failed copy
/// or checksum and is picked up again on the next pass.
fn archive_database(dir: &Path, expected: Option<&str>) -> io::Result<String> {
    let database = dir.join(DATABASE);
    let temporary = dir.join(".hub.sqlite.zst.partial");
    let result = write_archive(&database, &temporary, expected).and_then(|checksum| {
        fs::rename(&temporary, dir.join(ARCHIVE))?;
        #[cfg(unix)]
        File::open(dir)?.sync_all()?;
        fs::remove_file(&database)?;
        Ok(checksum)
    });
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn write_archive(database: &Path, archive: &Path, expected: Option<&str>) -> io::Result<String> {
    let mut reader = BufReader::with_capacity(64 * 1024, File::open(database)?);
    let mut encoder = zstd::stream::write::Encoder::new(File::create(archive)?, 1)?;
    let mut digest = Sha256::new();
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            break;
        }
        digest.update(chunk);
        encoder.write_all(chunk)?;
        let len = chunk.len();
        reader.consume(len);
    }
    let checksum = super::hex(&digest.finalize());
    if expected.is_some_and(|expected| expected != checksum) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "database checksum differs from its manifest",
        ));
    }
    encoder.finish()?.sync_all()?;

    let mut decoder = zstd::stream::read::Decoder::new(File::open(archive)?)?;
    let mut restored_digest = Sha256::new();
    io::copy(&mut decoder, &mut restored_digest)?;
    if super::hex(&restored_digest.finalize()) != checksum {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "archive checksum differs from its database",
        ));
    }
    Ok(checksum)
}

/// Only the hub's upkeep thread writes snapshots, so any staging it finds is from a prior pass.
pub(super) fn remove_abandoned(dir: &Path) -> Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(io_error("listing backups", &error)),
    };
    for entry in entries {
        let entry = entry.map_err(|e| io_error("listing backups", &e))?;
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(".snapshot-")
            && entry
                .file_type()
                .map_err(|e| io_error("listing backups", &e))?
                .is_dir()
        {
            fs::remove_dir_all(entry.path())
                .map_err(|e| io_error("removing an abandoned snapshot", &e))?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Retention {
    Expired,
    Hourly,
    Daily,
    Newest,
}

/// Returns completed backups in removal order, oldest first within each retention group.
fn snapshot_retention(dir: &Path, now: Timestamp) -> Result<Vec<(PathBuf, Retention)>> {
    let mut days = HashSet::new();
    let mut ordered = Vec::new();
    for (index, (at, path)) in snapshots(dir)?.into_iter().enumerate() {
        let daily = days.insert(at.day()) && now.seconds_since(at) < DAILY_DAYS * 86_400.0;
        let retention = match (index, daily) {
            (0, _) => Retention::Newest,
            (_, true) => Retention::Daily,
            (_, false) if index < SNAPSHOTS_KEPT => Retention::Hourly,
            _ => Retention::Expired,
        };
        ordered.push((path, retention));
    }
    ordered.reverse();
    ordered.sort_by_key(|(_, retention)| *retention);
    Ok(ordered)
}

fn remove_old_snapshot(path: &Path) -> Result<()> {
    fs::remove_dir_all(path)
        .map_err(|e| io_error(&format!("removing old snapshot {}", path.display()), &e))
}

/// Applies the count, age and byte limits to completed backups.
fn prune_snapshots(dir: &Path, now: Timestamp, budget_bytes: u64) -> Result<()> {
    let mut candidates = Vec::new();
    let mut total_bytes = 0;
    for (path, retention) in snapshot_retention(dir, now)? {
        if retention == Retention::Expired {
            remove_old_snapshot(&path)?;
            continue;
        }
        let bytes = snapshot_bytes(&path).map_err(|e| io_error("measuring a snapshot", &e))?;
        total_bytes += bytes;
        if retention != Retention::Newest {
            candidates.push((path, bytes));
        }
    }
    for (path, bytes) in candidates {
        if total_bytes <= budget_bytes {
            break;
        }
        remove_old_snapshot(&path)?;
        total_bytes -= bytes;
    }
    Ok(())
}

/// Counts stored bytes, including any raw database left by an upgrade that could not finish.
fn snapshot_bytes(path: &Path) -> io::Result<u64> {
    let mut bytes = 0;
    for entry in fs::read_dir(path)? {
        let metadata = entry?.metadata()?;
        if metadata.is_file() {
            bytes += metadata.len();
        }
    }
    Ok(bytes)
}

/// Writes today's export into `dir/exports`, then removes the exports no longer kept. Returns
/// the export's path.
pub fn export(conn: &Connection, dir: &Path, now: Timestamp) -> Result<PathBuf> {
    let exports = dir.join("exports");
    fs::create_dir_all(&exports).map_err(|e| io_error("creating the export directory", &e))?;
    let query = TicketQuery {
        all: true,
        ..TicketQuery::default()
    };
    let mut rows = Vec::new();
    for ticket in tickets::list(conn, &query, now)? {
        let id = ticket.id.to_string();
        rows.push(json!({
            "ticket": ticket,
            "comments": tickets::comments(conn, &id)?,
            "history": tickets::history(conn, &id)?,
        }));
    }
    let document = json!({
        "timestamp": now.to_string(),
        "seq": feed::current(conn)?.0,
        "tickets": rows,
    });
    let day = now.day();
    let path = exports.join(format!("{day}{EXPORT_SUFFIX}"));
    let partial = exports.join(format!(".{day}{EXPORT_SUFFIX}"));
    write_compressed(&partial, &document).map_err(|e| io_error("writing an export", &e))?;
    fs::rename(&partial, &path).map_err(|e| io_error("completing an export", &e))?;
    let mut kept = exports_by_day(&exports).map_err(|e| io_error("listing exports", &e))?;
    if kept.len() > EXPORTS_KEPT {
        for (_, old) in kept.drain(..kept.len() - EXPORTS_KEPT) {
            fs::remove_file(old).map_err(|e| io_error("removing an old export", &e))?;
        }
    }
    Ok(path)
}

fn write_compressed(path: &Path, document: &serde_json::Value) -> io::Result<()> {
    let mut encoder = zstd::stream::write::Encoder::new(File::create(path)?, EXPORT_LEVEL)?;
    serde_json::to_writer(&mut encoder, document)?;
    encoder.write_all(b"\n")?;
    encoder.finish()?.sync_all()
}

/// The day an export file is named after, compressed or not, or `None` for any other file.
fn export_day(name: &str) -> Option<&str> {
    if name.starts_with('.') {
        return None;
    }
    name.strip_suffix(EXPORT_SUFFIX)
        .or_else(|| name.strip_suffix(OLD_EXPORT_SUFFIX))
}

/// The completed exports in `exports`, oldest day first.
fn exports_by_day(exports: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(exports)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(day) = export_day(&name) {
            found.push((day.to_owned(), entry.path()));
        }
    }
    found.sort();
    Ok(found)
}

/// The day of the newest export in `dir/exports`, if any.
pub fn last_export_day(dir: &Path) -> Option<String> {
    exports_by_day(&dir.join("exports"))
        .ok()?
        .pop()
        .map(|(day, _)| day)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::upkeep::Upkeep;

    fn space(available: u64) -> DiskSpace {
        DiskSpace {
            total: u64::MAX,
            available,
        }
    }

    #[test]
    fn an_export_is_compressed_and_the_newest_seven_days_are_kept() {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-backup-export-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let exports = dir.join("exports");
        fs::create_dir_all(&exports).unwrap();
        // Uncompressed exports from before, one a day.
        for day in 20..=26 {
            fs::write(exports.join(format!("2026-11-{day}.json")), b"{}\n").unwrap();
        }
        assert_eq!(last_export_day(&dir).as_deref(), Some("2026-11-26"));
        let conn = ignite_store::hub::open_in_memory().unwrap();
        let now = Timestamp::parse("2026-11-27T12:30:00Z").unwrap();

        let path = export(&conn, &dir, now).unwrap();

        assert_eq!(path, exports.join("2026-11-27.json.zst"));
        let document: serde_json::Value =
            serde_json::from_slice(&zstd::stream::decode_all(File::open(&path).unwrap()).unwrap())
                .unwrap();
        assert_eq!(document["timestamp"], now.to_string());
        assert_eq!(last_export_day(&dir).as_deref(), Some("2026-11-27"));
        let mut left: Vec<String> = fs::read_dir(&exports)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left.len(), 7, "{left:?}");
        assert_eq!(left[0], "2026-11-21.json", "the oldest day is gone");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn checksum_failure_keeps_the_raw_backup() {
        let dir = ignite_core::test_files::temp_dir().join("backup-checksum-failure");
        let _ = fs::remove_dir_all(&dir);
        let at = Timestamp::parse("2026-11-21T12:30:00Z").unwrap();
        let path = dir.join(snapshot_name(at));
        fs::create_dir_all(&path).unwrap();
        let database = path.join(DATABASE);
        fs::write(&database, b"changed since the snapshot").unwrap();
        fs::write(path.join(MANIFEST), br#"{"sha256": "original"}"#).unwrap();

        // Legacy upgrades should defer when their archive would eat into live-write space.
        compress_existing(&dir, &|_| Ok(space(0))).unwrap();
        let error = compress_existing(&dir, &|_| Ok(space(u64::MAX))).unwrap_err();
        assert!(error.to_string().contains("differs from its manifest"));
        assert_eq!(fs::read(database).unwrap(), b"changed since the snapshot");
        assert!(!path.join(ARCHIVE).exists());
        assert!(!path.join(".hub.sqlite.zst.partial").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Backups filled the hub's disk: 48 hourly copies of a database of several gigabytes, and
    /// staging directories that restarts left behind and nothing removed.
    #[test]
    fn pruning_keeps_six_recent_snapshots_and_one_a_day_for_a_week() {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-backup-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let now = Timestamp::parse("2026-11-21T12:30:00Z").unwrap();
        // Hourly snapshots for the last ten days, and a staging directory from a restart.
        for hour in 1..=240 {
            let at = now.plus_seconds(-3_600.0 * f64::from(hour));
            fs::create_dir(dir.join(snapshot_name(at))).unwrap();
        }
        let abandoned = dir.join(".snapshot-2026-11-20T03-08-19.597Z");
        fs::create_dir(&abandoned).unwrap();
        let conn = ignite_store::hub::open_in_memory().unwrap();

        snapshot(&conn, &dir, now).unwrap();

        let kept = snapshots(&dir).unwrap();
        // The new snapshot and five more from the last hours, then the newest of each older day
        // within the week: today's earlier hours are already covered by the recent six.
        assert_eq!(kept.len(), 6 + 7, "{kept:?}");
        assert!(
            kept.iter()
                .all(|(at, _)| now.seconds_since(*at) < 7.0 * 86_400.0)
        );
        assert!(!abandoned.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pruning_by_bytes_drops_oldest_hourly_copies_before_daily_copies() {
        let dir = ignite_core::test_files::temp_dir().join("backup-byte-budget");
        fs::create_dir(&dir).unwrap();
        let newest = Timestamp::parse("2026-11-21T12:30:00Z").unwrap();
        let recent_hourly = newest.plus_seconds(-3_600.0);
        let older_hourly = newest.plus_seconds(-7_200.0);
        let yesterday = newest.plus_seconds(-86_400.0);
        let two_days_ago = newest.plus_seconds(-172_800.0);
        for (at, database_bytes) in [
            (newest, 48),
            (recent_hourly, 48),
            (older_hourly, 32),
            (yesterday, 40),
            (two_days_ago, 32),
        ] {
            let path = dir.join(snapshot_name(at));
            fs::create_dir(&path).unwrap();
            fs::write(path.join(DATABASE), vec![0; database_bytes]).unwrap();
            fs::write(path.join("manifest.json"), b"manifest").unwrap();
        }
        let kept = || {
            snapshots(&dir)
                .unwrap()
                .into_iter()
                .map(|(at, _)| at)
                .collect::<Vec<_>>()
        };

        prune_snapshots(&dir, newest, 200).unwrap();
        assert_eq!(kept(), [newest, recent_hourly, yesterday, two_days_ago]);

        prune_snapshots(&dir, newest, 104).unwrap();
        assert_eq!(kept(), [newest, yesterday]);

        prune_snapshots(&dir, newest, 1).unwrap();
        assert_eq!(kept(), [newest]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn upkeep_reclaims_staging_then_hourly_copies_before_writing_a_verified_snapshot() {
        let dir = ignite_core::test_files::temp_dir().join("backup-reclaim");
        let mut conn = ignite_store::hub::open_in_memory().unwrap();
        let now = Timestamp::parse("2026-11-21T12:30:00Z").unwrap();
        let ample_space = |_: &Path| Ok(space(u64::MAX));
        let daily =
            snapshot_with_space(&conn, &dir, now.plus_seconds(-86_400.0), &ample_space).unwrap();
        let older_hourly =
            snapshot_with_space(&conn, &dir, now.plus_seconds(-10_800.0), &ample_space).unwrap();
        let newer_hourly =
            snapshot_with_space(&conn, &dir, now.plus_seconds(-7_200.0), &ample_space).unwrap();
        let newest =
            snapshot_with_space(&conn, &dir, now.plus_seconds(-3_600.0), &ample_space).unwrap();
        let abandoned = dir.join(".snapshot-2026-11-21T12-23-00.000Z");
        fs::create_dir(&abandoned).unwrap();
        fs::write(abandoned.join(DATABASE), b"interrupted copy").unwrap();
        let staging = dir.join(format!(".snapshot-{}", snapshot_name(now)));
        let measurements = Cell::new(0);
        let mut upkeep = Upkeep::new(Some(dir.clone())).unwrap();

        let report = upkeep
            .pass_with_backup_space(&mut conn, now, &|path| {
                assert_eq!(path, dir);
                assert!(!abandoned.exists() && !staging.exists());
                assert!(daily.exists() && newest.exists());
                let phase = measurements.get();
                assert_eq!(older_hourly.exists(), phase == 0);
                assert_eq!(newer_hourly.exists(), phase < 2);
                measurements.set(phase + 1);
                // Deleting the first hourly copy yields no writable bytes, as can happen
                // when its blocks are still held by a filesystem snapshot.
                Ok(space(if phase < 2 { 0 } else { u64::MAX }))
            })
            .unwrap();

        assert_eq!(measurements.get(), 3);
        assert!(daily.exists() && newest.exists());
        assert!(!staging.exists());
        let published = report.snapshot.unwrap();
        let manifest: serde_json::Value =
            serde_json::from_reader(File::open(published.join(MANIFEST)).unwrap()).unwrap();
        let bytes = zstd::stream::decode_all(File::open(published.join(ARCHIVE)).unwrap()).unwrap();
        assert_eq!(
            manifest["sha256"],
            super::super::hex(&Sha256::digest(bytes))
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn upkeep_reports_the_shortfall_and_retries_without_removing_the_newest_backup() {
        let dir = ignite_core::test_files::temp_dir().join("backup-shortfall");
        let mut conn = ignite_store::hub::open_in_memory().unwrap();
        let now = Timestamp::parse("2026-11-21T12:30:00Z").unwrap();
        let newest = snapshot_with_space(&conn, &dir, now.plus_seconds(-3_600.0), &|_| {
            Ok(space(u64::MAX))
        })
        .unwrap();
        let hub_dir = dir.join("hub");
        fs::create_dir_all(&hub_dir).unwrap();
        let mut upkeep = Upkeep::new(Some(dir.clone()))
            .unwrap()
            .with_hub_dir(hub_dir.clone());
        // A cached result nobody looked up for two and a half days: kept while there is room,
        // deleted while there is not.
        let idle = now.plus_seconds(-2.5 * 86_400.0).to_string();
        conn.execute(
            "INSERT INTO results (check_name, hash, platform, outcome, machine, record, at,
                                  last_lookup)
             VALUES ('rust:a', 'h', '', 'pass', 'm1', 1, ?1, ?1)",
            [&idle],
        )
        .unwrap();
        let staging = dir.join(format!(".snapshot-{}", snapshot_name(now)));
        let available = LIVE_WRITE_HEADROOM_BYTES + database_bytes(&conn).unwrap();
        let shortfall = upkeep
            .pass_with_backup_space(&mut conn, now, &|path| {
                assert_eq!(path, dir);
                assert!(!staging.exists());
                // The volume has headroom for writers and can fit a raw copy alone.
                Ok(space(available))
            })
            .unwrap_err()
            .to_string();

        assert!(
            shortfall.contains(&dir.display().to_string()),
            "{shortfall}"
        );
        assert!(shortfall.contains("bytes required"), "{shortfall}");
        assert!(
            shortfall.contains(&format!("{available} bytes available")),
            "{shortfall}"
        );
        assert_eq!(snapshots(&dir).unwrap().len(), 1);
        assert!(newest.join(ARCHIVE).exists());
        assert!(!staging.exists());
        // The pass reclaimed space and recorded the shortfall for `ignite doctor`.
        let results: i64 = conn
            .query_row("SELECT count(*) FROM results", [], |row| row.get(0))
            .unwrap();
        assert_eq!(results, 0);
        let recorded = super::super::reclaim::shortfall(&hub_dir, now).unwrap();
        assert!(recorded.contains("bytes required"), "{recorded}");
        assert!(
            upkeep
                .pass_with_backup_space(&mut conn, now, &|_| Ok(space(u64::MAX)))
                .unwrap()
                .snapshot
                .is_some()
        );
        assert_eq!(super::super::reclaim::shortfall(&hub_dir, now), None);
        fs::remove_dir_all(dir).unwrap();
    }
}
