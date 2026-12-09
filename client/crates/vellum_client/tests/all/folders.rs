//! Every frozen data folder (`tests/folders/`, added to by `just freeze-install`) still opens
//! with this build: the settings read back as frozen, the unfinished game resumes to its next
//! decision, the finished games replay exactly, the games ledger reads, every deck loads and the
//! manual table's save opens. A failure names the folder, the file and the error.

use std::path::{Path, PathBuf};

use serde_json::Value;
use vellum_cards::CARDS;
use vellum_client::freeze_install;
use vellum_client::settings;
use vellum_session::protocol::Status;
use vellum_session::{Game, ReplayFile, SessionId};
use vellum_table_session::decks::{self, Decks};

const SESSION: SessionId = SessionId(0);

/// The frozen folders' files, by name, in sorted order, so that a folder added later is opened
/// without a change here.
fn folders() -> Vec<String> {
    let mut names: Vec<String> =
        vellum_test_files::read_dir("client/crates/vellum_client/tests/folders")
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".json.gz"))
            .collect();
    names.sort_unstable();
    names
}

#[test]
fn newest_frozen_folder_covers_current_formats() {
    let names = folders();
    let newest = names.last().expect("no frozen folder in tests/folders");
    let text =
        vellum_test_files::read_to_string("client/crates/vellum_client/tests/folders/formats.json")
            .expect("formats.json reads");
    let recorded: std::collections::BTreeMap<String, freeze_install::Formats> =
        serde_json::from_str(&text).expect("formats.json parses");
    let frozen = recorded
        .get(newest)
        .unwrap_or_else(|| panic!("formats.json has no entry for {newest}"));
    let current = freeze_install::Formats::current();
    for (name, build, saved) in [
        (
            "replay",
            u32::from(current.replay),
            u32::from(frozen.replay),
        ),
        ("table", current.table, frozen.table),
        ("settings", current.settings, frozen.settings),
    ] {
        assert!(
            build <= saved,
            "{name} format {build} exceeds {saved} in {newest}. Run `just freeze-install` before raising a format and commit the folder in the same change. Add a migration or an entry in `data/save-breaks.json`."
        );
    }
}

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

/// Unpacks the frozen folder `name` into a new temporary folder.
fn unpack(name: &str) -> Result<(tempfile::TempDir, PathBuf), String> {
    let source = vellum_test_files::root()
        .map_err(|e| e.to_string())?
        .join("client/crates/vellum_client/tests/folders")
        .join(name);
    let files = freeze_install::open(&source)?;
    let unexpected: Vec<&String> = files.keys().filter(|file| !is_data_file(file)).collect();
    if !unexpected.is_empty() {
        return Err(format!("non-data files in frozen folder: {unexpected:?}"));
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let root = dir.path().to_owned();
    for (file, bytes) in files {
        let path = root.join(&file);
        std::fs::create_dir_all(path.parent().expect("a file has a folder"))
            .and_then(|()| std::fs::write(&path, bytes))
            .map_err(|e| format!("{file}: {e}"))?;
    }
    Ok((dir, root))
}

/// The names of the files in `dir/<sub>` with `extension`, sorted.
fn listing(dir: &Path, sub: &str, extension: &str) -> Result<Vec<PathBuf>, String> {
    let folder = dir.join(sub);
    let entries = std::fs::read_dir(&folder).map_err(|e| format!("{sub}/: {e}"))?;
    let mut paths: Vec<PathBuf> = entries
        .map(|e| e.map(|e| e.path()).map_err(|e| format!("{sub}/: {e}")))
        .collect::<Result<_, _>>()?;
    paths.retain(|p| p.extension().is_some_and(|x| x == extension));
    paths.sort();
    Ok(paths)
}

/// Whether every entry of `frozen` is in `now`, recursively. Fields this build added to a
/// nested object are allowed; the settings `version` is migrated, so it is not compared.
fn holds(frozen: &Value, now: &Value, at: &str, wrong: &mut Vec<String>) {
    match (frozen, now) {
        (Value::Object(frozen), Value::Object(now)) => {
            for (key, value) in frozen {
                if at.is_empty() && key == "version" {
                    continue;
                }
                let at = if at.is_empty() {
                    key.clone()
                } else {
                    format!("{at}.{key}")
                };
                match now.get(key) {
                    Some(now) => holds(value, now, &at, wrong),
                    None => wrong.push(format!("{at} is gone")),
                }
            }
        }
        _ if frozen == now => {}
        _ => wrong.push(format!("{at} was {frozen}, is {now}")),
    }
}

fn check_settings(dir: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(dir.join("settings.json"))
        .map_err(|e| format!("settings.json: {e}"))?;
    let frozen: Value = serde_json::from_str(&text).map_err(|e| format!("settings.json: {e}"))?;
    let frozen = settings::migrate(frozen).map_err(|e| format!("settings.json: {e}"))?;
    let loaded = settings::load(dir);
    if let Some(problem) = loaded.problem {
        return Err(format!("settings.json: {problem}"));
    }
    let Some(read) = loaded.settings else {
        return Err("settings.json: no settings were read".to_owned());
    };
    // The read settings, written again, hold every value in the migrated frozen file.
    let again = dir.join("again");
    settings::save(&again, read, &loaded.unknown).map_err(|e| format!("settings.json: {e}"))?;
    let written = std::fs::read_to_string(again.join("settings.json"))
        .map_err(|e| format!("settings.json: {e}"))?;
    let now: Value = serde_json::from_str(&written).map_err(|e| format!("settings.json: {e}"))?;
    let mut wrong = Vec::new();
    holds(&frozen, &now, "", &mut wrong);
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(format!("settings.json: {}", wrong.join("; ")))
    }
}

/// Plays each game in `replays/` as far as it was recorded. A game that ended replays exactly;
/// one that did not resumes to a decision. Returns how many of each there were.
fn check_games(dir: &Path) -> Result<(usize, usize), String> {
    let (mut over, mut open) = (0, 0);
    for path in listing(dir, "replays", "json")? {
        let name = format!("replays/{}", path.file_name().unwrap().to_string_lossy());
        let file = ReplayFile::load(&path, &CARDS).map_err(|e| format!("{name}: {e:?}"))?;
        let (_, view) = Game::from_replay(&CARDS, &file, SESSION)
            .map_err(|e| format!("{name}: it does not resume: {e:?}"))?;
        if matches!(view.status, Status::Over { .. }) {
            Game::replay_exactly(&CARDS, &file, SESSION)
                .map_err(|e| format!("{name}: it does not replay exactly: {e:?}"))?;
            over += 1;
        } else {
            // Resumed, the game waits at a decision of its own or of the agent's.
            if !matches!(view.status, Status::Deciding { .. } | Status::Thinking) {
                return Err(format!(
                    "{name}: it resumed to {:?}, no decision",
                    view.status
                ));
            }
            open += 1;
        }
    }
    Ok((over, open))
}

fn check_ledger(dir: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(dir.join("games.jsonl"))
        .map_err(|e| format!("games.jsonl: {e}"))?;
    let mut lines = 0;
    for (n, line) in text.lines().enumerate() {
        let game: Value =
            serde_json::from_str(line).map_err(|e| format!("games.jsonl line {}: {e}", n + 1))?;
        for field in ["date", "commit", "agent", "result", "turns"] {
            if game.get(field).is_none() {
                return Err(format!("games.jsonl line {}: no {field}", n + 1));
            }
        }
        lines += 1;
    }
    if lines == 0 {
        return Err("games.jsonl: no games".to_owned());
    }
    Ok(())
}

fn check_decks(dir: &Path) -> Result<(), String> {
    let saved =
        decks::list(&Decks::new(dir.join("decks"))).map_err(|e| format!("decks/: {e:?}"))?;
    if saved.is_empty() {
        return Err("decks/: no decks".to_owned());
    }
    Ok(())
}

fn check_tables(dir: &Path) -> Result<(), String> {
    let saves = listing(dir, "tables", "jsonl")?;
    if saves.is_empty() {
        return Err("tables/: no table save".to_owned());
    }
    for path in saves {
        let name = format!("tables/{}", path.file_name().unwrap().to_string_lossy());
        let file = std::fs::File::open(&path).map_err(|e| format!("{name}: {e}"))?;
        vellum_table::save::open(std::io::BufReader::new(file))
            .map_err(|e| format!("{name}: {e:?}"))?;
    }
    Ok(())
}

#[test]
fn every_frozen_folder_still_opens() {
    let names = folders();
    assert!(!names.is_empty(), "no frozen folder in tests/folders");
    let mut failures = Vec::new();
    for name in &names {
        let opened = unpack(name).and_then(|(_guard, dir)| {
            check_settings(&dir)?;
            let (over, open) = check_games(&dir)?;
            if over == 0 || open == 0 {
                return Err(format!(
                    "replays/: {over} finished and {open} unfinished games, wanted both"
                ));
            }
            check_ledger(&dir)?;
            check_decks(&dir)?;
            check_tables(&dir)
        });
        if let Err(e) = opened {
            failures.push(format!("{name}: {e}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
