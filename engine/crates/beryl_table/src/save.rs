//! The host's append-only manual-table save format.

use std::fmt;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Seek, SeekFrom, Write};

use serde::{Deserialize, Serialize};

use crate::state::MarkerSource;

pub mod migrate;
use crate::{Chance, Entry, Log, Refusal, Table};

/// The version of the save format, written in each save's header and checked when one is
/// read. Raised when an older reader would misread a save, with a step added to
/// [`migrate::CHAIN`] (see the policy there).
pub const FORMAT: u32 = 1;

#[derive(Debug)]
pub enum SaveError {
    Io(io::Error),
    Json(serde_json::Error),
    MissingHeader,
    UnsupportedFormat(u32),
    Replay {
        entry: u32,
        refusal: Refusal,
    },
    InvalidEntry(u32),
    /// A migration from format `from` left the save in format `to` instead of the next one.
    UpgradeLeft {
        from: u32,
        to: u32,
    },
}

impl fmt::Display for SaveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(formatter),
            Self::Json(error) => error.fmt(formatter),
            Self::MissingHeader => formatter.write_str("Manual table save is missing its header"),
            Self::UnsupportedFormat(format) => {
                write!(formatter, "Unsupported manual table save format {format}")
            }
            Self::Replay { entry, refusal } => write!(
                formatter,
                "Could not replay table entry {entry}: {refusal:?}"
            ),
            Self::InvalidEntry(entry) => {
                write!(formatter, "Invalid or inconsistent table entry {entry}")
            }
            Self::UpgradeLeft { from, to } => write!(
                formatter,
                "Upgrading a manual table save from format {from} left format {to}"
            ),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<io::Error> for SaveError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for SaveError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

#[derive(Deserialize, Serialize)]
struct Header<T> {
    format: u32,
    seed: u64,
    initial: T,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    metadata: Option<serde_json::Value>,
}

/// Writes the first line. Use the table from before the first saved entry.
pub fn write_header(writer: impl Write, initial: &Table, seed: u64) -> Result<(), SaveError> {
    write_header_with_metadata(writer, initial, seed, None)
}

/// Writes a header with optional host session settings in addition to the game state.
pub fn write_header_with_metadata(
    writer: impl Write,
    initial: &Table,
    seed: u64,
    metadata: Option<serde_json::Value>,
) -> Result<(), SaveError> {
    write_line(
        writer,
        &Header {
            format: FORMAT,
            seed,
            initial,
            metadata,
        },
    )
}

/// The file stores the action and its outcomes. Derived changes, snapshots
/// and log wording can evolve without changing the save format.
#[derive(Serialize, Deserialize)]
struct SavedEntry<T> {
    n: u32,
    by: crate::Seat,
    action: T,
    outcomes: Vec<u32>,
    /// Versioned per entry so an existing append-only save can continue under
    /// explicit reveal permissions after its older entries have been replayed.
    ///
    /// This is a format change made without raising [`FORMAT`], and it stays a branch in
    /// [`Replay::entry`] rather than a step of [`migrate::CHAIN`]. One file can hold both kinds
    /// of entry, because a save begun before explicit reveals was continued after them. A step
    /// could only mark the old entries, which already say what they are by lacking the flag: it
    /// cannot rewrite one into an explicit-reveal entry, since what an old entry revealed is
    /// known only by replaying it under the old rule. Raising `FORMAT` for no rewrite would
    /// only make every new save unreadable to an older build.
    #[serde(default)]
    explicit_reveals: bool,
}

/// Appends one complete entry to the host's save.
pub fn append(writer: impl Write, entry: &Entry) -> Result<(), SaveError> {
    write_line(
        writer,
        &SavedEntry {
            n: entry.n,
            by: entry.by,
            action: &entry.action,
            outcomes: crate::log::outcomes(&entry.changes).collect(),
            explicit_reveals: !entry.legacy_reveals,
        },
    )
}

fn write_line(mut writer: impl Write, data: &impl Serialize) -> Result<(), SaveError> {
    let mut line = serde_json::to_vec(data)?;
    line.push(b'\n');
    writer.write_all(&line)?;
    Ok(())
}

// Read the version independently so a newer header can change its shape.
#[derive(Deserialize)]
struct Version {
    format: u32,
}

/// Rebuilds the table and its snapshots from the recorded actions and outcomes. A save of an
/// older format is upgraded first ([`migrate`]).
pub fn open(reader: impl BufRead) -> Result<(Table, Log), SaveError> {
    let (table, log, _) = open_with_chance(reader)?;
    Ok((table, log))
}

/// Also restores the host's random stream so play can resume after the save.
pub fn open_with_chance(reader: impl BufRead) -> Result<(Table, Log, Chance), SaveError> {
    let (state, (), _) = read_save(reader, &migrate::CHAIN, |_| Ok(()))?;
    Ok(state)
}

/// Replays a save and validates its upgraded metadata without changing the file.
pub fn open_with_metadata_through<T>(
    reader: impl BufRead,
    chain: &[migrate::Step],
    validate: impl FnOnce(Option<serde_json::Value>) -> Result<T, SaveError>,
) -> Result<(Table, Log, Chance, T), SaveError> {
    let ((table, log, chance), metadata, _) = read_save(reader, chain, validate)?;
    Ok((table, log, chance, metadata))
}

/// A save reopened for appending ([`open_for_append`]).
#[must_use]
pub struct Reopened {
    pub table: Table,
    pub log: Log,
    pub chance: Chance,
    /// The whole save in the current format, when the file held an older one. The file is
    /// then left as it was, and the caller must replace it with these bytes before appending,
    /// because current-format entries appended to an older save would mix two formats.
    pub migrated: Option<Vec<u8>>,
}

/// Reopens an existing read/write save file. Discards an interrupted final line and positions
/// the file for the next append. A save of an older format is upgraded in memory and returned
/// in [`Reopened::migrated`], and the file is not changed.
pub fn open_for_append(file: &mut File) -> Result<Reopened, SaveError> {
    open_for_append_through(file, &migrate::CHAIN)
}

/// [`open_for_append`] with `chain` in place of [`migrate::CHAIN`], so that a test can upgrade
/// a save from a format that does not exist yet. The current format is the one after the last
/// step of `chain`.
pub fn open_for_append_through(
    file: &mut File,
    chain: &[migrate::Step],
) -> Result<Reopened, SaveError> {
    let (reopened, ()) = open_for_append_with_metadata_through(file, chain, |_| Ok(()))?;
    Ok(reopened)
}

/// Validates upgraded metadata before truncating an interrupted append or returning a rewrite.
pub fn open_for_append_with_metadata_through<T>(
    file: &mut File,
    chain: &[migrate::Step],
    validate: impl FnOnce(Option<serde_json::Value>) -> Result<T, SaveError>,
) -> Result<(Reopened, T), SaveError> {
    file.rewind()?;
    let ((table, log, chance), metadata, read) =
        read_save(BufReader::new(&mut *file), chain, validate)?;
    let migrated = match read {
        Read::Current { complete_len } => {
            file.set_len(complete_len)?;
            file.seek(SeekFrom::Start(complete_len))?;
            None
        }
        Read::Migrated(bytes) => Some(bytes),
    };
    Ok((
        Reopened {
            table,
            log,
            chance,
            migrated,
        },
        metadata,
    ))
}

/// How a save's lines were read, besides the game state they rebuilt.
enum Read {
    /// The save is in the current format, and its complete lines end at this byte.
    Current { complete_len: u64 },
    /// The save was older, and these are its complete lines in the current format.
    Migrated(Vec<u8>),
}

type ReadResult<T> = ((Table, Log, Chance), T, Read);

/// Replays a save whose current format is the one after `chain`'s last step.
fn read_save<T>(
    mut reader: impl BufRead,
    chain: &[migrate::Step],
    validate: impl FnOnce(Option<serde_json::Value>) -> Result<T, SaveError>,
) -> Result<ReadResult<T>, SaveError> {
    let mut line = Vec::new();
    let mut complete_len = reader.read_until(b'\n', &mut line)? as u64;
    if !line.ends_with(b"\n") {
        return Err(SaveError::MissingHeader);
    }
    let version: Version = serde_json::from_slice(&line)?;
    if usize::try_from(version.format).ok() == Some(chain.len() + 1) {
        let mut header: Header<Table> = serde_json::from_slice(&line)?;
        let metadata = validate(header.metadata.take())?;
        let mut replay = Replay::start(header);
        loop {
            line.clear();
            let bytes = reader.read_until(b'\n', &mut line)?;
            if !line.ends_with(b"\n") {
                // A crash can interrupt the last append. The prior complete lines
                // are still valid and contain all previously committed actions.
                break;
            }
            replay.entry(serde_json::from_slice(&line)?)?;
            complete_len += bytes as u64;
        }
        return Ok((replay.finish(), metadata, Read::Current { complete_len }));
    }

    // An older (or unknown) format: every complete line, upgraded as JSON, then replayed. As
    // above, an interrupted final line is dropped.
    let mut lines = vec![serde_json::from_slice::<serde_json::Value>(&line)?];
    loop {
        line.clear();
        reader.read_until(b'\n', &mut line)?;
        if !line.ends_with(b"\n") {
            break;
        }
        lines.push(serde_json::from_slice(&line)?);
    }
    let mut lines = migrate::upgrade(lines, chain)?.into_iter();
    let header = lines.next().ok_or(SaveError::MissingHeader)?;
    let mut bytes = Vec::new();
    write_line(&mut bytes, &header)?;
    let mut header: Header<Table> = serde_json::from_value(header)?;
    let metadata = validate(header.metadata.take())?;
    let mut replay = Replay::start(header);
    for entry in lines {
        write_line(&mut bytes, &entry)?;
        replay.entry(serde_json::from_value(entry)?)?;
    }
    Ok((replay.finish(), metadata, Read::Migrated(bytes)))
}

/// The table, log and random stream rebuilt so far from a save's header and entries.
struct Replay {
    table: Table,
    log: Log,
    fresh: Chance,
}

impl Replay {
    fn start(header: Header<Table>) -> Self {
        let mut table = header.initial;
        // Older headers can only recover the controller and preview from the source
        // they saved. If it is gone, use the saved active seat for the controller.
        // The entries below still capture both values at creation during replay.
        for marker in table.markers.values_mut() {
            let source = table.objects.get(&marker.source);
            if marker.controller.is_none() {
                marker.controller = Some(source.map_or(table.active, |object| object.controller));
            }
            if marker.display_source.is_none() {
                marker.display_source = source.map(MarkerSource::capture);
            }
        }
        Self {
            log: Log::new(&table),
            table,
            fresh: Chance::fresh(header.seed),
        }
    }

    fn entry(&mut self, saved: SavedEntry<crate::Action>) -> Result<(), SaveError> {
        let Self { table, log, fresh } = self;
        if log.tip().checked_add(1) != Some(saved.n) {
            return Err(SaveError::InvalidEntry(saved.n));
        }
        let mut replay = fresh.replay_and_advance(saved.outcomes);
        let applied = if saved.explicit_reveals {
            log.apply(table, saved.by, &saved.action, &mut replay)
        } else {
            log.apply_legacy_save_entry(table, saved.by, &saved.action, &mut replay)
        };
        applied.map_err(|refusal| SaveError::Replay {
            entry: saved.n,
            refusal,
        })?;
        if !replay.update_fresh(fresh) {
            return Err(SaveError::InvalidEntry(saved.n));
        }
        Ok(())
    }

    fn finish(self) -> (Table, Log, Chance) {
        (self.table, self.log, self.fresh)
    }
}
