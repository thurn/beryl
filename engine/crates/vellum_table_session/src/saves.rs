//! Hosted table files and the information needed to reopen their listeners.

use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, BufRead, BufReader, Seek, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vellum_messages::Msg;
use vellum_protocol::ipc::SavedTable;
use vellum_table::save::{self, SaveError};
use vellum_table::{Chance, Entry, Log, Table};

/// Settings and the original transport invite for a new hosted table.
#[derive(Clone, Serialize, Deserialize)]
pub struct HostSettings {
    pub name: String,
    pub invite: String,
    pub secret: String,
    pub starting_life: i32,
    pub starting_hand_size: u16,
}

impl HostSettings {
    pub fn new(
        name: impl Into<String>,
        invite: impl Into<String>,
        secret: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            invite: invite.into(),
            secret: secret.into(),
            starting_life: 20,
            starting_hand_size: 7,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Metadata {
    pub(super) settings: HostSettings,
    pub(super) guest: Option<String>,
}

pub(super) struct Save {
    pub(super) path: PathBuf,
    file: Option<File>,
    pub(super) metadata: Metadata,
}

impl Save {
    pub(super) fn create(
        directory: &Path,
        settings: HostSettings,
        table: &Table,
        seed: u64,
    ) -> Result<Self, SaveError> {
        Self::create_file(directory, settings, table, seed).inspect_err(|error| {
            vellum_session::journal::write_failed(
                "table",
                &format!("{}: {error}", directory.display()),
            );
        })
    }

    fn create_file(
        directory: &Path,
        settings: HostSettings,
        table: &Table,
        seed: u64,
    ) -> Result<Self, SaveError> {
        fs::create_dir_all(directory)?;
        let metadata = Metadata {
            settings,
            guest: None,
        };
        let fields = serde_json::to_value(&metadata)?;
        let mut staged = tempfile::NamedTempFile::new_in(directory)?;
        save::write_header_with_metadata(&mut staged, table, seed, Some(fields))?;
        staged.as_file().sync_all()?;
        let id = format!("{:016x}", RandomState::new().hash_one(seed));
        let path = path_for(directory, &id)?;
        let file = staged
            .persist_noclobber(&path)
            .map_err(|error| error.error)?;
        Ok(Self {
            path,
            file: Some(file),
            metadata,
        })
    }

    pub(super) fn open(
        directory: &Path,
        id: &str,
    ) -> Result<(Self, Table, Log, Chance), SaveError> {
        Self::open_through(directory, id, &save::migrate::CHAIN)
    }

    /// [`Save::open`] with `chain` in place of the save format's migrations, so that a test
    /// can reopen a save of a format that does not exist yet. A save of an older format is
    /// rewritten whole in the current one before anything is appended to it.
    fn open_through(
        directory: &Path,
        id: &str,
        chain: &[save::migrate::Step],
    ) -> Result<(Self, Table, Log, Chance), SaveError> {
        let path = path_for(directory, id)?;
        let mut file = OpenOptions::new().read(true).write(true).open(&path)?;
        let (reopened, metadata) =
            save::open_for_append_with_metadata_through(&mut file, chain, metadata_from_value)?;
        let mut save = Self {
            path,
            file: Some(file),
            metadata,
        };
        if let Some(bytes) = reopened.migrated {
            save.rewrite(&bytes).inspect_err(|error| {
                vellum_session::journal::write_failed(
                    "table",
                    &format!("{}: {error}", save.path.display()),
                );
            })?;
        }
        Ok((save, reopened.table, reopened.log, reopened.chance))
    }

    /// Replaces the whole save with `bytes` atomically, as after a migration. The caller
    /// may append only once the replacement is durable.
    fn rewrite(&mut self, bytes: &[u8]) -> Result<(), SaveError> {
        let path = self.path.clone();
        let directory = path
            .parent()
            .ok_or_else(|| io::Error::other("the table save has no folder"))?;
        let mut staged = tempfile::NamedTempFile::new_in(directory)?;
        staged.write_all(bytes)?;
        staged.as_file().sync_all()?;
        self.replace_save(staged, |staged, path| {
            staged.persist(path).map_err(|error| error.error)
        })?;
        // Appending can sync the replacement file, but only syncing the directory makes
        // its name durable after a power loss.
        #[cfg(unix)]
        File::open(directory)?.sync_all()?;
        Ok(())
    }

    pub(super) fn id(&self) -> &str {
        self.path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("generated table id")
    }

    pub(super) fn append(&mut self, entry: &Entry) -> Result<(), SaveError> {
        self.append_entry(entry).inspect_err(failed)
    }

    fn append_entry(&mut self, entry: &Entry) -> Result<(), SaveError> {
        let Some(file) = &mut self.file else {
            return Err(io::Error::other("The table save must be reopened.").into());
        };
        let offset = file.stream_position()?;
        let result = save::append(&mut *file, entry).and_then(|()| Ok(file.sync_data()?));
        // Restore the last complete end before accepting any subsequent action.
        // If the file cannot be repaired, leave it to open_for_append on resume.
        if result.is_err()
            && file
                .set_len(offset)
                .and_then(|()| file.sync_data())
                .and_then(|()| file.seek(io::SeekFrom::Start(offset)))
                .is_err()
        {
            self.file = None;
        }
        result
    }

    pub(super) fn reserve_guest(&mut self, name: &str) -> Result<(), SaveError> {
        self.reserve_name(name).inspect_err(failed)
    }

    fn reserve_name(&mut self, name: &str) -> Result<(), SaveError> {
        if self.file.is_none() {
            return Err(io::Error::other("The table save must be reopened.").into());
        }
        let mut current = BufReader::new(File::open(&self.path)?);
        let mut header = read_header(&mut current)?;
        header["metadata"]["guest"] = serde_json::Value::String(name.to_owned());

        // A guest can redial as soon as Welcome arrives. Persist the name first
        // and replace the header atomically so interruption leaves a usable save.
        let directory = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("the table save has no folder"))?;
        let mut staged = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(&mut staged, &header)?;
        staged.write_all(b"\n")?;
        io::copy(&mut current, &mut staged)?;
        staged.as_file().sync_all()?;

        drop(current);
        self.replace_save(staged, |staged, path| {
            staged.persist(path).map_err(|error| error.error)
        })?;
        self.metadata.guest = Some(name.to_owned());
        Ok(())
    }

    /// Replaces the save file with `staged` using `persist`, then keeps appending to the
    /// replacement. If `persist` fails, reopens the old save at its end so appends continue.
    ///
    /// Windows requires every handle to the destination to be closed before a file can replace
    /// it, so both handles are dropped first. `persist` is a parameter so that a test can make
    /// the replacement fail on any operating system.
    fn replace_save(
        &mut self,
        staged: tempfile::NamedTempFile,
        persist: impl FnOnce(tempfile::NamedTempFile, &Path) -> io::Result<File>,
    ) -> Result<(), SaveError> {
        drop(self.file.take());
        match persist(staged, &self.path) {
            Ok(file) => {
                self.file = Some(file);
                Ok(())
            }
            Err(error) => {
                self.file = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&self.path)
                    .and_then(|mut file| {
                        file.seek(io::SeekFrom::End(0))?;
                        Ok(file)
                    })
                    .ok();
                Err(error.into())
            }
        }
    }
}

/// Reports a failed write of a table save to the journal, as kind `table`.
fn failed(error: &SaveError) {
    vellum_session::journal::write_failed("table", error);
}

pub(super) fn list(directory: &Path) -> Result<Vec<SavedTable>, SaveError> {
    list_through(directory, &save::migrate::CHAIN)
}

fn list_through(
    directory: &Path,
    chain: &[save::migrate::Step],
) -> Result<Vec<SavedTable>, SaveError> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut tables = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_file()
            && path.extension().is_some_and(|ext| ext == "jsonl")
            && let Some(id) = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|id| valid_id(id))
        {
            // An unreadable save should not hide the other tables on the start screen, and
            // it is listed with why it cannot be resumed.
            let readable = read_hosted(&path, chain);
            let (host, guest, unreadable) = match readable {
                Ok(metadata) => (metadata.settings.name, metadata.guest, None),
                Err(error) => {
                    let metadata = File::open(&path)
                        .ok()
                        .and_then(|file| read_current_metadata(file, chain).ok());
                    match metadata {
                        Some(metadata) => (metadata.settings.name, metadata.guest, Some(error)),
                        None => (id.to_owned(), None, Some(error)),
                    }
                }
            };
            if let Some(error) = &unreadable {
                eprintln!("Cannot read table {id}: {error}");
            }
            tables.push(SavedTable {
                id: id.to_owned(),
                host,
                guest,
                unreadable: unreadable.map(|error| Msg::error_cause(error.to_string())),
            });
        }
    }
    tables.sort_unstable_by(|left, right| left.id.cmp(&right.id));
    Ok(tables)
}

pub(super) fn invite(directory: &Path, id: &str) -> Result<String, SaveError> {
    invite_through(directory, id, &save::migrate::CHAIN)
}

fn invite_through(
    directory: &Path,
    id: &str,
    chain: &[save::migrate::Step],
) -> Result<String, SaveError> {
    Ok(read_hosted(&path_for(directory, id)?, chain)?
        .settings
        .invite)
}

fn read_hosted(path: &Path, chain: &[save::migrate::Step]) -> Result<Metadata, SaveError> {
    let file = File::open(path)?;
    let (_, _, _, metadata) =
        save::open_with_metadata_through(BufReader::new(file), chain, metadata_from_value)?;
    Ok(metadata)
}

fn metadata_from_value(value: Option<serde_json::Value>) -> Result<Metadata, SaveError> {
    Ok(serde_json::from_value(
        value.ok_or(SaveError::MissingHeader)?,
    )?)
}

fn valid_id(id: &str) -> bool {
    id.len() == 16
        && id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn path_for(directory: &Path, id: &str) -> io::Result<PathBuf> {
    if !valid_id(id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid table id.",
        ));
    }
    Ok(directory.join(format!("{id}.jsonl")))
}

// Retain the host name for a damaged current-format save. Older headers must first migrate.
fn read_current_metadata(
    reader: impl io::Read,
    chain: &[save::migrate::Step],
) -> Result<Metadata, SaveError> {
    let header = read_header(BufReader::new(reader))?;
    if header.get("format").and_then(serde_json::Value::as_u64) != Some((chain.len() + 1) as u64) {
        return Err(SaveError::MissingHeader);
    }
    Ok(serde_json::from_value(
        header
            .get("metadata")
            .cloned()
            .ok_or(SaveError::MissingHeader)?,
    )?)
}

fn read_header(mut reader: impl BufRead) -> Result<serde_json::Value, SaveError> {
    let mut line = Vec::new();
    reader.read_until(b'\n', &mut line)?;
    if !line.ends_with(b"\n") {
        return Err(SaveError::MissingHeader);
    }
    Ok(serde_json::from_slice(&line)?)
}

#[cfg(test)]
mod tests {
    use vellum_table::action::Adjustment;
    use vellum_table::{Action, Seat};

    use super::*;

    /// Finds the failed write of kind `table` whose error mentions `needle`, which tests
    /// running meanwhile cannot have produced.
    fn reported(needle: &str) -> bool {
        vellum_session::journal::recent(vellum_session::journal::CAPACITY)
            .iter()
            .any(|record| {
                record.source == "write"
                    && record.data["kind"] == "table"
                    && record.data["error"]
                        .as_str()
                        .is_some_and(|error| error.contains(needle))
            })
    }

    #[test]
    fn a_save_that_cannot_be_created_is_returned_and_reported() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("create-blocked-by-a-file");
        fs::write(&file, b"not a folder").unwrap();
        let result = Save::create(
            &file,
            HostSettings::new("Host", "invite", "secret"),
            &Table::new(2),
            42,
        );
        assert!(result.is_err());
        assert!(reported("create-blocked-by-a-file"));
    }

    #[test]
    fn an_entry_that_cannot_be_appended_is_returned_and_reported() {
        let directory = tempfile::tempdir().unwrap();
        let table = Table::new(2);
        let mut log = Log::new(&table);
        let mut save = Save::create(
            directory.path(),
            HostSettings::new("Host", "invite", "secret-append"),
            &table,
            42,
        )
        .unwrap();
        // A save whose file could not be repaired after an earlier failure has none open.
        save.file = None;
        let mut table = table;
        let entry = log
            .apply(
                &mut table,
                Seat(0),
                &Action::Life {
                    seat: Seat(0),
                    adjustment: Adjustment::Add(1),
                },
                &mut Chance::fresh(42),
            )
            .unwrap();
        assert!(save.append(entry).is_err());
        assert!(reported("must be reopened"));
    }

    #[test]
    fn failed_guest_reservation_preserves_the_log_and_allows_retry() {
        let directory = tempfile::tempdir().unwrap();
        let mut table = Table::new(2);
        let mut log = Log::new(&table);
        let mut chance = Chance::fresh(42);
        let settings = HostSettings::new("Host", "invite", "secret");
        let mut save = Save::create(directory.path(), settings, &table, 42).unwrap();
        let id = save.id().to_owned();
        let action = Action::Life {
            seat: Seat(0),
            adjustment: Adjustment::Add(1),
        };
        let entry = log
            .apply(&mut table, Seat(0), &action, &mut chance)
            .unwrap();
        save.append(entry).unwrap();
        let before = fs::read(&save.path).unwrap();

        // Stage a replacement and make the replacement step fail, as Windows does while
        // another handle holds the save open.
        let staged = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
        let result = save.replace_save(staged, |_, _| Err(io::Error::other("denied")));
        assert!(result.is_err());
        assert!(save.metadata.guest.is_none());
        assert_eq!(fs::read(&save.path).unwrap(), before);
        let entry = log
            .apply(&mut table, Seat(0), &action, &mut chance)
            .unwrap();
        save.append(entry).unwrap();

        save.reserve_guest("Guest").unwrap();
        drop(save);
        let (save, _, replayed, _) = Save::open(directory.path(), &id).unwrap();
        assert_eq!(save.metadata.guest.as_deref(), Some("Guest"));
        assert_eq!(replayed.entries(), log.entries());
    }

    /// A hosted save with two entries, written and closed. Returns its id.
    fn saved_with_two_entries(directory: &Path, host: &str) -> String {
        let mut table = Table::new(2);
        let mut log = Log::new(&table);
        let mut chance = Chance::fresh(42);
        let settings = HostSettings::new(host, "invite", "secret");
        let mut save = Save::create(directory, settings, &table, 42).unwrap();
        for _ in 0..2 {
            let entry = log
                .apply(&mut table, Seat(0), &life(), &mut chance)
                .unwrap();
            save.append(entry).unwrap();
        }
        save.id().to_owned()
    }

    fn life() -> Action {
        Action::Life {
            seat: Seat(0),
            adjustment: Adjustment::Add(1),
        }
    }

    fn lines_of(path: &Path) -> Vec<serde_json::Value> {
        fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// A save of an older format is replaced whole by its upgraded lines when it is reopened,
    /// so the next entry is appended to a file that is all in the current format.
    #[test]
    fn a_migrated_save_is_rewritten_whole_before_the_next_append() {
        // A synthetic format 2, whose entries name their `action`, where format 1 said `act`.
        const ACT_TO_ACTION: save::migrate::Step = |mut lines| {
            lines[0]["format"] = 2.into();
            let settings = lines[0]["metadata"]["settings"].as_object_mut().unwrap();
            let name = settings.remove("old_host").unwrap();
            let invite = settings.remove("old_invite").unwrap();
            settings.insert("name".into(), name);
            settings.insert("invite".into(), invite);
            for entry in &mut lines[1..] {
                let fields = entry.as_object_mut().unwrap();
                let action = fields.remove("act").unwrap();
                fields.insert("action".to_owned(), action);
            }
            Ok(lines)
        };
        let chain = [ACT_TO_ACTION];
        let directory = tempfile::tempdir().unwrap();
        let id = saved_with_two_entries(directory.path(), "Host");
        let path = path_for(directory.path(), &id).unwrap();
        let mut old = String::new();
        for (at, mut line) in lines_of(&path).into_iter().enumerate() {
            if at == 0 {
                let settings = line["metadata"]["settings"].as_object_mut().unwrap();
                let name = settings.remove("name").unwrap();
                let invite = settings.remove("invite").unwrap();
                settings.insert("old_host".into(), name);
                settings.insert("old_invite".into(), invite);
            } else {
                let fields = line.as_object_mut().unwrap();
                let action = fields.remove("action").unwrap();
                fields.insert("act".to_owned(), action);
            }
            old.push_str(&line.to_string());
            old.push('\n');
        }
        fs::write(&path, &old).unwrap();

        let listed = list_through(directory.path(), &chain).unwrap();
        assert_eq!(listed[0].host, "Host");
        assert!(listed[0].unreadable.is_none());
        assert_eq!(
            invite_through(directory.path(), &id, &chain).unwrap(),
            "invite"
        );
        assert_eq!(fs::read(&path).unwrap(), old.as_bytes());

        let (mut save, mut table, mut log, mut chance) =
            Save::open_through(directory.path(), &id, &chain).unwrap();
        assert_eq!(save.metadata.settings.name, "Host");
        assert_eq!(log.entries().len(), 2);
        let rewritten = lines_of(&path);
        assert_eq!(rewritten[0]["format"], 2);
        assert!(
            rewritten[1..]
                .iter()
                .all(|entry| entry.get("act").is_none())
        );

        let entry = log
            .apply(&mut table, Seat(0), &life(), &mut chance)
            .unwrap();
        save.append(entry).unwrap();
        drop(save);
        let lines = lines_of(&path);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0]["format"], 2);
        assert!(lines[1..].iter().all(|entry| entry.get("action").is_some()));
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let reopened = save::open_for_append_through(&mut file, &chain).unwrap();
        assert!(reopened.migrated.is_none());
        assert_eq!(reopened.log.entries(), log.entries());
    }

    #[test]
    fn invalid_metadata_never_changes_the_save() {
        const INVALID: save::migrate::Step = |mut lines| {
            lines[0]["format"] = 2.into();
            lines[0]["metadata"]["settings"] = serde_json::Value::Null;
            Ok(lines)
        };
        let directory = tempfile::tempdir().unwrap();
        let id = saved_with_two_entries(directory.path(), "Host");
        let path = path_for(directory.path(), &id).unwrap();
        let mut original = fs::read(&path).unwrap();
        original.extend_from_slice(b"{interrupted");
        fs::write(&path, &original).unwrap();
        assert!(Save::open_through(directory.path(), &id, &[INVALID]).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);

        // Current-format saves also validate metadata before trimming an interrupted line.
        let mut lines: Vec<serde_json::Value> = original
            .split(|&byte| byte == b'\n')
            .take(3)
            .map(|line| serde_json::from_slice(line).unwrap())
            .collect();
        lines[0]["metadata"]["settings"] = serde_json::Value::Null;
        let mut invalid = String::new();
        for line in &lines {
            invalid.push_str(&line.to_string());
            invalid.push('\n');
        }
        invalid.push_str("{interrupted");
        fs::write(&path, &invalid).unwrap();
        assert!(Save::open(directory.path(), &id).is_err());
        assert_eq!(fs::read(&path).unwrap(), invalid.as_bytes());
    }

    /// A save damaged before its last line still cannot be opened, but the start screen lists
    /// it with the reason beside the readable tables.
    #[test]
    fn the_list_shows_an_unreadable_save_with_its_reason() {
        let directory = tempfile::tempdir().unwrap();
        let good = saved_with_two_entries(directory.path(), "Good");
        let damaged = saved_with_two_entries(directory.path(), "Damaged");
        let path = path_for(directory.path(), &damaged).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let mut lines: Vec<&str> = text.lines().collect();
        lines[1] = "{not json";
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        let headless = "0123456789abcdef";
        fs::write(path_for(directory.path(), headless).unwrap(), "no header\n").unwrap();

        let listed = list(directory.path()).unwrap();
        let find = |id: &str| listed.iter().find(|table| table.id == id).unwrap();
        assert_eq!(listed.len(), 3);
        assert_eq!(find(&good).unreadable, None);
        assert_eq!(find(&damaged).host, "Damaged");
        assert!(find(&damaged).unreadable.is_some());
        assert_eq!(find(headless).host, headless);
        assert!(find(headless).unreadable.is_some());
        assert!(Save::open(directory.path(), &damaged).is_err());
    }
}
