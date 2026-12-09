//! `vellum --freeze-install` freezes a data folder with every kind of file the app keeps, and
//! records the format numbers it was written with.

use std::path::Path;

use serde_json::Value;
use vellum_client::freeze_install::{self, Formats};

fn is_data_file(name: &str) -> bool {
    if matches!(name, "settings.json" | "games.jsonl") {
        return true;
    }
    let ext = Path::new(name).extension().and_then(|e| e.to_str());
    matches!(
        (name.split_once('/'), ext),
        (Some(("decks" | "replays", _)), Some("json")) | (Some(("tables", _)), Some("jsonl"))
    )
}

#[test]
fn freezing_an_install_writes_every_kind_of_file_and_records_its_formats() {
    let into = tempfile::tempdir().expect("temp folder");
    let frozen = freeze_install::freeze(into.path()).expect("the folder freezes");
    let files = freeze_install::open(&frozen.path).expect("the frozen folder opens");
    let in_folder = |folder: &str| -> Vec<&String> {
        files
            .keys()
            .filter(|name| name.starts_with(folder))
            .collect()
    };

    assert!(files.contains_key("settings.json"), "the settings");
    assert!(files.contains_key("games.jsonl"), "the games ledger");
    assert_eq!(in_folder("decks/").len(), 2, "two decks");
    let replays = in_folder("replays/");
    assert_eq!(
        replays.len(),
        3,
        "a finished, a conceded and an unfinished game"
    );
    let tables = in_folder("tables/");
    assert!(
        !tables.is_empty(),
        "the manual table's save: {:?}",
        files.keys()
    );
    let unexpected: Vec<&String> = files.keys().filter(|name| !is_data_file(name)).collect();
    assert!(
        unexpected.is_empty(),
        "non-data files in frozen folder: {unexpected:?}"
    );

    let settings: Value = serde_json::from_slice(&files["settings.json"]).unwrap();
    assert_eq!(
        settings["version"],
        Value::from(Formats::current().settings)
    );

    let recorded = freeze_install::recorded(into.path()).expect("formats.json reads");
    let name = frozen
        .path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(recorded.get(&name), Some(&Formats::current()));
}
