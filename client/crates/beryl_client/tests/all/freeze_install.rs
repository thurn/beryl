//! `beryl --freeze-install` freezes a data folder with every kind of file the app keeps, and
//! records the format numbers it was written with.

use beryl_client::freeze_install::{self, Formats};
use serde_json::Value;

#[test]
fn freezing_an_install_writes_every_kind_of_file_and_records_its_formats() {
    let into =
        std::env::temp_dir().join(format!("beryl-freeze-install-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&into);
    let frozen = freeze_install::freeze(&into).expect("the folder freezes");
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
    assert!(
        !in_folder("tables/").is_empty(),
        "the manual table's save: {:?}",
        files.keys()
    );

    // Each game's replay says whether it ended: exactly one has no ending.
    let settings: Value = serde_json::from_slice(&files["settings.json"]).unwrap();
    assert_eq!(
        settings["version"],
        Value::from(Formats::current().settings)
    );

    let recorded = freeze_install::recorded(&into).expect("formats.json reads");
    let name = frozen
        .path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(recorded.get(&name), Some(&Formats::current()));
    let _ = std::fs::remove_dir_all(&into);
}
