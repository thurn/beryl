//! Upgrading old manual-table saves. A save names its format in its header's `format` field;
//! reading one runs its lines up a chain of migrations, each upgrading the lines of one format
//! to the next as JSON, until they are in the format this build writes ([`FORMAT`]). The
//! replay sees only that format, and a save reopened for appending is rewritten whole in it
//! first (`Reopened::migrated`).
//!
//! # Policy
//!
//! A change that breaks a save, a change to the format or one that makes an old save replay
//! differently, comes in the same commit as either
//!
//! - a migration: bump [`FORMAT`], add the step from the old format to the end of [`CHAIN`]
//!   with a test of its own, and leave the steps before it alone; or
//! - an entry with `"kind": "table"` in `data/save-breaks.json` for each frozen save that no
//!   migration can carry past the change: where it stops matching and why (a rules fix cites
//!   the Comprehensive Rules).
//!
//! `every_frozen_table_save_still_plays` in `vellum_session` replays the corpus in
//! `tests/table-saves/` and checks the final table against its frozen JSON. Run
//! `just freeze-saves --table FILE` to add a save in the format it was written in.

use serde::Deserialize;
use serde_json::Value;

use super::{FORMAT, SaveError};

/// One migration: the lines of a save of format `n`, its header then its entries, upgraded
/// to format `n + 1`. A step sets the header's `format` to `n + 1`.
pub type Step = fn(Vec<Value>) -> Result<Vec<Value>, SaveError>;

/// The migrations, in order: the first upgrades a format 1 save to format 2. Its length is
/// [`FORMAT`] less one.
pub const CHAIN: [Step; FORMAT as usize - 1] = [];

/// `lines`, a save of any format this build knows, in the format it writes.
pub fn to_current(lines: Vec<Value>) -> Result<Vec<Value>, SaveError> {
    upgrade(lines, &CHAIN)
}

/// `lines` run up `chain`, whose step `i` upgrades format `i + 1`, to the format after its
/// last step. Fails on a format newer than that or below 1, a step that fails, or a step that
/// does not leave the save one format newer.
pub fn upgrade(mut lines: Vec<Value>, chain: &[Step]) -> Result<Vec<Value>, SaveError> {
    let current = chain.len() + 1;
    let mut version = format_of(&lines)?;
    if version == 0 || version > current {
        return Err(SaveError::UnsupportedFormat(as_u32(version)));
    }
    while version < current {
        lines = chain[version - 1](lines)?;
        let next = format_of(&lines)?;
        if next != version + 1 {
            return Err(SaveError::UpgradeLeft {
                from: as_u32(version),
                to: as_u32(next),
            });
        }
        version = next;
    }
    Ok(lines)
}

/// The `format` of the header, the first of `lines`.
fn format_of(lines: &[Value]) -> Result<usize, SaveError> {
    #[derive(Deserialize)]
    struct Version {
        format: u32,
    }
    let header = lines.first().ok_or(SaveError::MissingHeader)?;
    let version = Version::deserialize(header)?;
    Ok(version.format as usize)
}

fn as_u32(version: usize) -> u32 {
    u32::try_from(version).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;
    use crate::action::Adjustment;
    use crate::save::{self, open_for_append_through};
    use crate::{Action, Chance, Log, Seat, Table};

    /// A synthetic format 1 to 2 for the chain's own test: the header's `name` renamed `title`.
    const RENAME: Step = |mut lines| {
        let header = lines[0].as_object_mut().unwrap();
        let name = header.remove("name").unwrap();
        header.insert("title".to_owned(), name);
        header.insert("format".to_owned(), 2.into());
        Ok(lines)
    };

    /// A synthetic format 2 to 3: each entry gains `turns`.
    const ADD_TURNS: Step = |mut lines| {
        for entry in &mut lines[1..] {
            entry["turns"] = 0.into();
        }
        lines[0]["format"] = 3.into();
        Ok(lines)
    };

    /// A step that leaves the format as it was.
    const FORGETS_THE_FORMAT: Step = Ok;

    #[test]
    fn the_chain_has_a_step_from_every_older_format() {
        assert_eq!(CHAIN.len(), FORMAT as usize - 1);
    }

    #[test]
    fn a_save_runs_up_the_chain_from_its_format_in_order() {
        let chain: [Step; 2] = [RENAME, ADD_TURNS];
        let v1 = vec![json!({ "format": 1, "name": "x" }), json!({ "n": 1 })];
        assert_eq!(
            upgrade(v1, &chain).unwrap(),
            [
                json!({ "format": 3, "title": "x" }),
                json!({ "n": 1, "turns": 0 })
            ]
        );
        let v2 = vec![json!({ "format": 2, "title": "y" }), json!({ "n": 1 })];
        assert_eq!(
            upgrade(v2, &chain).unwrap(),
            [
                json!({ "format": 3, "title": "y" }),
                json!({ "n": 1, "turns": 0 })
            ]
        );
        let v3 = vec![
            json!({ "format": 3, "title": "z" }),
            json!({ "n": 1, "turns": 4 }),
        ];
        assert_eq!(upgrade(v3.clone(), &chain).unwrap(), v3);
    }

    #[test]
    fn a_step_that_skips_a_format_or_a_format_below_one_fails() {
        let chain: [Step; 1] = [FORGETS_THE_FORMAT];
        assert!(matches!(
            upgrade(vec![json!({ "format": 1 })], &chain),
            Err(SaveError::UpgradeLeft { from: 1, to: 1 })
        ));
        assert!(matches!(
            upgrade(vec![json!({ "format": 0 })], &chain),
            Err(SaveError::UnsupportedFormat(0))
        ));
        assert!(matches!(
            upgrade(vec![], &chain),
            Err(SaveError::MissingHeader)
        ));
    }

    /// A save file of one entry, at a path no other test uses.
    fn saved_file(name: &str) -> (PathBuf, Vec<u8>) {
        let path = std::env::temp_dir().join(format!(
            "vellum-table-migrate-{name}-{}.jsonl",
            std::process::id()
        ));
        let mut table = Table::new(2);
        let mut log = Log::new(&table);
        let mut chance = Chance::fresh(7);
        let mut bytes = Vec::new();
        save::write_header(&mut bytes, &table, 7).unwrap();
        let action = Action::Life {
            seat: Seat(0),
            adjustment: Adjustment::Add(1),
        };
        let entry = log
            .apply(&mut table, Seat(0), &action, &mut chance)
            .unwrap();
        save::append(&mut bytes, entry).unwrap();
        (path, bytes)
    }

    fn with_format(bytes: &[u8], format: u32) -> Vec<u8> {
        let mut lines: Vec<Value> = bytes
            .split(|&byte| byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).unwrap())
            .collect();
        lines[0]["format"] = format.into();
        let mut out = Vec::new();
        for line in lines {
            serde_json::to_writer(&mut out, &line).unwrap();
            out.push(b'\n');
        }
        out
    }

    fn file_holding(path: &PathBuf, bytes: &[u8]) -> fs::File {
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        file.write_all(bytes).unwrap();
        file
    }

    #[test]
    fn a_save_from_a_newer_format_is_refused_and_left_unchanged() {
        let (path, bytes) = saved_file("newer");
        let newer = with_format(&bytes, 4);
        let mut file = file_holding(&path, &newer);
        let chain: [Step; 2] = [RENAME, ADD_TURNS];
        assert!(matches!(
            open_for_append_through(&mut file, &chain),
            Err(SaveError::UnsupportedFormat(4))
        ));
        drop(file);
        assert_eq!(fs::read(&path).unwrap(), newer);
        fs::remove_file(path).unwrap();
    }

    /// A save of an older format replays upgraded, and the file stays as it was until the
    /// caller replaces it with the upgraded lines, which carry the current format.
    #[test]
    fn an_older_save_reopens_upgraded_and_leaves_the_file_to_the_caller() {
        const MARK: Step = |mut lines| {
            lines[0]["format"] = 2.into();
            for entry in &mut lines[1..] {
                entry["upgraded"] = true.into();
            }
            Ok(lines)
        };
        let (path, bytes) = saved_file("older");
        let mut interrupted = bytes.clone();
        interrupted.extend_from_slice(b"{\"n\":2");
        let mut file = file_holding(&path, &interrupted);
        let reopened = open_for_append_through(&mut file, &[MARK]).unwrap();
        assert_eq!(reopened.log.entries().len(), 1);
        let migrated = String::from_utf8(reopened.migrated.unwrap()).unwrap();
        let lines: Vec<Value> = migrated
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 2, "the interrupted line is dropped");
        assert_eq!(lines[0]["format"], 2);
        assert_eq!(lines[1]["upgraded"], true);
        drop(file);
        assert_eq!(fs::read(&path).unwrap(), interrupted);
        fs::remove_file(path).unwrap();
    }
}
