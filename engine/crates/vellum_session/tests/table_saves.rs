//! Frozen manual-table saves must still replay through the normal save reader.
//! The legacy reveal save comes from the writer before explicit reveal permissions. It
//! includes a guest moving a hand card they remember after the host undoes the reveal.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

use flate2::read::MultiGzDecoder;
use vellum_session::corpus::table;
use vellum_session::migrate::{self, Break, SaveKind};
use vellum_table::action::Adjustment;
use vellum_table::{Action, Chance, Log, Seat, Table, save};

const DIR: &str = "engine/crates/vellum_session/tests/table-saves";

fn decompress(gzip: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    MultiGzDecoder::new(gzip).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn check(bytes: &[u8], ending: &str, listed: Option<&Break>) -> Result<(), String> {
    let result = save::open(bytes)
        .map_err(|error| error.to_string())
        .and_then(|(table, _)| {
            let reached = serde_json::to_string(&table).map_err(|error| error.to_string())?;
            if reached == ending.trim_end() {
                Ok(())
            } else {
                Err("the final table differs from its frozen fingerprint".to_owned())
            }
        });
    let Some(listed) = listed else {
        return result;
    };
    if result.is_ok() {
        return Err("it plays to its end again: take it off the breaks list".to_owned());
    }

    // The first line is the header. Hold the save to every complete action before the listed
    // zero-based index, as the replay corpus does.
    let mut lines = bytes.split_inclusive(|&byte| byte == b'\n');
    let mut prefix_len = 0;
    for _ in 0..=listed.entry {
        let Some(line) = lines.next().filter(|line| line.ends_with(b"\n")) else {
            return Err(format!(
                "the breaks list holds it to entry {}, past the end of the log",
                listed.entry
            ));
        };
        prefix_len += line.len();
    }
    save::open(&bytes[..prefix_len])
        .map(|_| ())
        .map_err(|error| format!("it fails before the listed entry {}: {error}", listed.entry))
}

fn frozen_stems() -> BTreeSet<String> {
    let mut saves = BTreeSet::new();
    let mut endings = BTreeSet::new();
    for entry in vellum_test_files::read_dir(DIR).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if let Some(stem) = name.strip_suffix(".json.gz") {
            saves.insert(stem.to_owned());
        } else if let Some(stem) = name.strip_suffix(".end.json") {
            endings.insert(stem.to_owned());
        }
    }
    assert!(!saves.is_empty(), "no saves in {DIR}");
    assert_eq!(saves, endings, "frozen table saves and fingerprints differ");
    saves
}

fn check_frozen(stem: &str, listed: Option<&Break>) -> Result<(), String> {
    let dir = Path::new(DIR);
    let gzip = vellum_test_files::read(dir.join(format!("{stem}.json.gz")))
        .map_err(|error| error.to_string())?;
    let bytes = decompress(&gzip).map_err(|error| error.to_string())?;
    let ending = vellum_test_files::read_to_string(dir.join(format!("{stem}.end.json")))
        .map_err(|error| error.to_string())?;
    check(&bytes, &ending, listed)
}

#[test]
fn every_frozen_table_save_still_plays() {
    let stems = frozen_stems();
    let breaks: Vec<_> = migrate::breaks()
        .unwrap()
        .into_iter()
        .filter(|entry| entry.kind == SaveKind::Table)
        .collect();
    for entry in &breaks {
        assert!(
            entry
                .save
                .strip_suffix(".json.gz")
                .is_some_and(|stem| stems.contains(stem)),
            "the breaks list names {}, no manual-table save",
            entry.save
        );
    }
    let failures: Vec<_> = stems
        .iter()
        .filter_map(|stem| {
            let name = format!("{stem}.json.gz");
            let listed = breaks.iter().find(|entry| entry.save == name);
            check_frozen(stem, listed)
                .err()
                .map(|error| format!("{name}: {error}"))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "manual-table saves that no longer play as frozen (add a migration or a table break):\n{}",
        failures.join("\n")
    );
}

/// A save written by this build, so these checks also work when a frozen save has a break.
fn one_action() -> (Vec<u8>, String) {
    let mut bytes = Vec::new();
    let mut table = Table::new(1);
    let mut log = Log::new(&table);
    let mut chance = Chance::fresh(1);
    let seat = Seat(0);
    save::write_header(&mut bytes, &table, 1).unwrap();
    let entry = log
        .apply(
            &mut table,
            seat,
            &Action::Life {
                seat,
                adjustment: Adjustment::Add(1),
            },
            &mut chance,
        )
        .unwrap();
    save::append(&mut bytes, entry).unwrap();
    (bytes, serde_json::to_string(&table).unwrap())
}

#[test]
fn a_changed_action_in_a_frozen_copy_fails_even_when_it_still_replays() {
    let dir = tempfile::tempdir().unwrap();
    let (bytes, ending) = one_action();
    table::freeze(dir.path(), "original", &bytes, &ending).unwrap();

    let gzip = std::fs::read(dir.path().join("original.json.gz")).unwrap();
    let original = String::from_utf8(decompress(&gzip).unwrap()).unwrap();
    assert_eq!(check(original.as_bytes(), &ending, None), Ok(()));
    let altered = original.replacen("\"add\":1", "\"add\":2", 1);
    assert_ne!(original, altered, "the fixture must include an adjustment");
    table::freeze(dir.path(), "changed", altered.as_bytes(), &ending).unwrap();

    let gzip = std::fs::read(dir.path().join("changed.json.gz")).unwrap();
    let ending = std::fs::read_to_string(dir.path().join("changed.end.json")).unwrap();
    let bytes = decompress(&gzip).unwrap();
    assert_eq!(
        check(&bytes, &ending, None),
        Err("the final table differs from its frozen fingerprint".to_owned())
    );
}

#[test]
fn a_listed_table_save_must_replay_up_to_its_break() {
    let (mut bytes, ending) = one_action();
    let mut listed = Break {
        kind: SaveKind::Table,
        save: "game.json.gz".to_owned(),
        entry: 1,
        reason: "The action is no longer recognized.".to_owned(),
        cr: None,
        commit: None,
    };
    assert!(
        check(&bytes, &ending, Some(&listed))
            .unwrap_err()
            .contains("take it off the breaks list")
    );

    bytes.extend_from_slice(b"{}\n");
    assert_eq!(check(&bytes, &ending, Some(&listed)), Ok(()));
    listed.entry += 1;
    assert!(
        check(&bytes, &ending, Some(&listed))
            .unwrap_err()
            .contains("fails before the listed entry")
    );
}
