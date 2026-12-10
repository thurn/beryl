//! `vellum --freeze-install <folder>` (`just freeze-install`): freezes a whole data folder, as
//! `vellum_cli freeze-saves` freezes saved games. A later build opens each frozen folder to check
//! that it still reads what this build wrote: the settings, an unfinished game, a finished
//! game, the games ledger, the deck library and a manual table's save.
//!
//! The folder is built from the current build in a temporary folder, which is handed to the
//! session as its data folder directly: no environment variable names it. Three seeded games
//! are played there with the `random` agent, which answers every decision quickly, in place of
//! the person: one to its end, one that a person starts and concedes (the only game the games
//! ledger records), and one that is stopped part way, so that its replay is unfinished. Two decks
//! are saved, a manual table is hosted on a local link, and the settings are written
//! with a non-default value in every field. The files are then stored as one gzipped JSON object
//! from file name to base64 contents, `<date>-<12 of the commit>.json.gz` in
//! `tests/folders/`, and `formats.json` beside it records the format numbers the folder was
//! written with.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use app_client::Input;
use app_client::command::{Reply, SessionCommand};
use app_client::settings::{
    FontScale, FpsLimit, Graphics, Locale, ReduceMotion, RenderScale, Setting, Settings,
    WindowMode, WindowSize,
};
use base64::Engine as _;
use flate2::Compression;
use flate2::write::GzEncoder;
use game_manual::manual::{bindings::Bindings, commands};
use serde::{Deserialize, Serialize};
use vellum_host::Inbox;
use vellum_protocol::StartRequest;
use vellum_protocol::ipc::TableLink;
use vellum_protocol::ipc::decks::DeckImportRequest;
use vellum_protocol::protocol::Status;
use vellum_shell::Dirs;

use crate::session::{Live, Session};
use crate::settings::{self, Unknown};

/// The file in a folder of frozen folders that records each one's format numbers, by file name.
pub const FORMATS: &str = "formats.json";

/// The agent that answers for both seats, and for the person in the games it plays for them.
const AGENT: &str = "random";
/// The seeds of the three games: finished, conceded and unfinished.
const SEEDS: [u32; 3] = [20_261_201, 20_261_202, 20_261_203];
/// How many views of the unfinished game are seen before it is stopped.
const VIEWS_BEFORE_STOP: usize = 30;
/// How long a wait for the session may last. The games are quick: this only catches a hang.
const HANG: Duration = Duration::from_secs(600);

/// The numbers of the formats a data folder's files are in. A build that raises one must freeze
/// a folder first, so that the next build opens a folder of the older format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Formats {
    /// The replay format version (`vellum_session::replay::FORMAT_VERSION`).
    pub replay: u8,
    /// The manual table save's `FORMAT`.
    pub table: u32,
    /// The settings file's `version`.
    pub settings: u32,
}

impl Formats {
    /// The formats this build writes.
    #[must_use]
    pub fn current() -> Self {
        Self {
            replay: vellum_session::replay::FORMAT_VERSION,
            table: vellum_table::save::FORMAT,
            settings: settings::VERSION,
        }
    }
}

/// What a freeze wrote.
#[derive(Debug)]
pub struct Frozen {
    /// The frozen folder's file, in the folder of frozen folders.
    pub path: PathBuf,
    /// The formats the folder was written in, as `formats.json` records them.
    pub formats: Formats,
    /// The files the folder holds, by relative path with `/`, and their sizes in bytes.
    pub files: BTreeMap<String, usize>,
}

impl Frozen {
    /// What the folder holds, one line a file.
    #[must_use]
    pub fn print(&self) -> String {
        let mut lines = vec![format!("froze {}", self.path.display())];
        lines.push(format!(
            "formats: replay {}, table {}, settings {}",
            self.formats.replay, self.formats.table, self.formats.settings
        ));
        for (name, size) in &self.files {
            lines.push(format!("  {name} ({size} bytes)"));
        }
        lines.join("\n")
    }
}

/// Builds a data folder from this build, stores it in `into` as `<date>-<commit>.json.gz`, and
/// adds its formats to `formats.json` there.
///
/// # Errors
///
/// When a game or a command fails, the folder cannot be read, `into` cannot be written, or a
/// folder frozen from this commit on this date is there already.
pub fn freeze(into: &Path) -> Result<Frozen, String> {
    let root = std::env::temp_dir().join(format!("vellum-freeze-install-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dirs = Dirs {
        data: root.join("data"),
        logs: root.join("logs"),
        bugs: root.join("bugs"),
    };
    let built = build(&dirs).and_then(|()| files(&dirs.data));
    let _ = std::fs::remove_dir_all(&root);
    let files = built?;
    let commit: String = env!("VELLUM_COMMIT").chars().take(12).collect();
    let name = format!("{}-{commit}.json.gz", vellum_session::corpus::today());
    let path = into.join(&name);
    if path.exists() {
        return Err(format!("{} is frozen already", path.display()));
    }
    let formats = Formats::current();
    std::fs::create_dir_all(into).map_err(|e| format!("{}: {e}", into.display()))?;
    store(&path, &files)?;
    record(into, &name, formats)?;
    Ok(Frozen {
        path,
        formats,
        files: files
            .into_iter()
            .map(|(name, bytes)| (name, bytes.len()))
            .collect(),
    })
}

/// The formats of each frozen folder in `dir`, by file name.
///
/// # Errors
///
/// When `formats.json` exists and does not read.
pub fn recorded(dir: &Path) -> Result<BTreeMap<String, Formats>, String> {
    let path = dir.join(FORMATS);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// The files of the frozen folder at `path`, by relative path.
///
/// # Errors
///
/// When the file does not read as `freeze` writes it.
pub fn open(path: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let failed = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let gz = std::fs::File::open(path).map_err(|e| failed(&e))?;
    let encoded: BTreeMap<String, String> =
        serde_json::from_reader(flate2::read::GzDecoder::new(std::io::BufReader::new(gz)))
            .map_err(|e| failed(&e))?;
    encoded
        .into_iter()
        .map(|(name, text)| {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(text)
                .map_err(|e| failed(&e))?;
            Ok((name, bytes))
        })
        .collect()
}

fn record(into: &Path, name: &str, formats: Formats) -> Result<(), String> {
    let mut all = recorded(into)?;
    all.insert(name.to_owned(), formats);
    // One line a folder, so that adding one adds a line.
    let lines: Vec<String> = all
        .iter()
        .map(|(name, formats)| {
            let formats = serde_json::to_string(formats).expect("formats serialize");
            format!("  {}: {formats}", serde_json::Value::from(name.as_str()))
        })
        .collect();
    let path = into.join(FORMATS);
    std::fs::write(&path, format!("{{\n{}\n}}\n", lines.join(",\n")))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn store(path: &Path, files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let encoded: BTreeMap<&str, String> = files
        .iter()
        .map(|(name, bytes)| {
            let text = base64::engine::general_purpose::STANDARD.encode(bytes);
            (name.as_str(), text)
        })
        .collect();
    let mut gz = GzEncoder::new(Vec::new(), Compression::best());
    serde_json::to_writer(&mut gz, &encoded).expect("a listing serializes");
    let bytes = gz.finish().expect("gzip writes to memory");
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Every file under `data`, by path relative to it with `/`.
fn files(data: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    fn walk(root: &Path, dir: &Path, found: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
        let failed = |path: &Path, e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        for entry in std::fs::read_dir(dir).map_err(|e| failed(dir, &e))? {
            let path = entry.map_err(|e| failed(dir, &e))?.path();
            if path.is_dir() {
                walk(root, &path, found)?;
            } else if path.file_name().is_some_and(|name| name == settings::LOCK) {
                // The settings lock file is an operating-system lock, not data.
            } else {
                let relative = path.strip_prefix(root).expect("under the root");
                let name: Vec<String> = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect();
                let bytes = std::fs::read(&path).map_err(|e| failed(&path, &e))?;
                found.insert(name.join("/"), bytes);
            }
        }
        Ok(())
    }
    let mut found = BTreeMap::new();
    walk(data, data, &mut found)?;
    Ok(found)
}

/// Writes every kind of file a data folder holds into `dirs.data`, from this build.
fn build(dirs: &Dirs) -> Result<(), String> {
    settings::save(&dirs.data, changed_settings(), &Unknown::new())?;
    finished_game(dirs)?;
    conceded_game(dirs)?;
    unfinished_game(dirs)?;
    decks_and_table(dirs)
}

/// A session over `dirs` and the views it sends. `dirs.logs` and `dirs.bugs` sit beside
/// `dirs.data`, so nothing written to them can enter the frozen data folder.
fn session(dirs: &Dirs) -> (Live, Receiver<Input>) {
    let (sender, inbox) = channel();
    (
        Live::new(Some(dirs.clone()), Inbox::new(sender, || true)),
        inbox,
    )
}

/// Waits for inputs until `found` returns something.
fn wait<T>(
    inbox: &Receiver<Input>,
    what: &str,
    mut found: impl FnMut(Input) -> Option<T>,
) -> Result<T, String> {
    loop {
        match inbox.recv_timeout(HANG) {
            Ok(input) => {
                if let Some(result) = found(input) {
                    return Ok(result);
                }
            }
            Err(RecvTimeoutError::Timeout) => return Err(format!("no {what} in {HANG:?}")),
            Err(RecvTimeoutError::Disconnected) => {
                return Err(format!("the session ended: {what}"));
            }
        }
    }
}

/// Waits for a view that says the game is over.
fn over(inbox: &Receiver<Input>) -> Result<(), String> {
    wait(inbox, "game over", |input| match input {
        Input::Update(update) if matches!(update.view.status, Status::Over { .. }) => Some(()),
        _ => None,
    })
}

/// A game the agent plays for the person, to its end.
fn finished_game(dirs: &Dirs) -> Result<(), String> {
    let (live, inbox) = session(dirs);
    let mut live = live.played_by(
        AGENT,
        AGENT,
        vellum_protocol::DECKS[0].key,
        u64::from(SEEDS[0]),
    )?;
    live.begin();
    let ended = over(&inbox);
    live.end();
    ended
}

/// A game a person starts and concedes: the games ledger records only such games, as the
/// person's.
fn conceded_game(dirs: &Dirs) -> Result<(), String> {
    let (mut live, inbox) = session(dirs);
    live.begin();
    let reply = live.run(SessionCommand::Start(StartRequest {
        format: None,
        opponents: None,
        agent: AGENT.to_owned(),
        seed: Some(SEEDS[1]),
        fair: false,
        deck: vellum_protocol::DECKS[0].key.to_owned(),
        opponent_deck: None,
        work: None,
    }));
    if let Reply::Started(Err(error)) = reply {
        return Err(format!("the game did not start: {error:?}"));
    }
    let session = wait(&inbox, "the first view", |input| match input {
        Input::Update(update) => Some(update.session),
        _ => None,
    })?;
    let reply = live.run(SessionCommand::Concede(session));
    if let Reply::Done(Err(error)) = reply {
        return Err(format!("the concession failed: {error:?}"));
    }
    let ended = over(&inbox);
    live.end();
    ended
}

/// A game the agent plays until `VIEWS_BEFORE_STOP` views have been sent, and then stops, so
/// that the replay it saved ends mid-game.
fn unfinished_game(dirs: &Dirs) -> Result<(), String> {
    let (live, inbox) = session(dirs);
    let mut live = live.played_by(
        AGENT,
        AGENT,
        vellum_protocol::DECKS[0].key,
        u64::from(SEEDS[2]),
    )?;
    live.begin();
    let mut views = 0;
    let stopped = wait(&inbox, "enough views", |input| {
        let Input::Update(update) = input else {
            return None;
        };
        if matches!(update.view.status, Status::Over { .. }) {
            return Some(Err("the game ended before it could be stopped".to_owned()));
        }
        views += 1;
        (views >= VIEWS_BEFORE_STOP).then_some(Ok(()))
    });
    live.end();
    stopped??;
    Ok(())
}

/// Two saved decks, and a hosted manual table, whose save is in the folder.
fn decks_and_table(dirs: &Dirs) -> Result<(), String> {
    let (mut live, _inbox) = session(dirs);
    live.begin();
    for (name, text) in [
        ("Islands", "36 Island\n4 Counterspell\n\n8 Negate"),
        (
            "Plains",
            "36 Plains\n4 Swords to Plowshares\n\n8 Disenchant",
        ),
    ] {
        let reply = live.run(SessionCommand::DeckImport(DeckImportRequest {
            name: name.to_owned(),
            text: Some(text.to_owned()),
            cod: None,
        }));
        if let Reply::DeckImport(Err(error)) = reply {
            return Err(format!("the deck {name} was not saved: {error:?}"));
        }
    }
    // A hosted table is the one whose save is kept in the folder (`tables/<id>.jsonl`); a link
    // of `Local` reaches no network host.
    let reply = live.run(SessionCommand::TableHost {
        link: TableLink::Local,
        name: "Host".to_owned(),
    });
    if let Reply::TableOpen(Err(error)) = reply {
        return Err(format!("the table did not open: {error:?}"));
    }
    live.end();
    Ok(())
}

/// Settings with a value in every field of the file that is not the default's, and the file's
/// current version.
#[must_use]
pub fn changed_settings() -> Settings {
    let mut changed = Settings::default();
    for setting in [
        Setting::Master(55),
        Setting::Music(12),
        Setting::Effects(99),
        Setting::MuteInBackground(false),
        Setting::FullControl(true),
        Setting::AutoTap(false),
        Setting::AutoOrder(false),
        Setting::AutoReplacement(false),
        Setting::Locale(Locale::Japanese),
        Setting::CollectCrashReports(true),
        Setting::CollectGameplayLogs(true),
        Setting::Graphics(Graphics::Enhanced),
        Setting::FpsLimit(FpsLimit::Thirty),
        Setting::WindowMode(WindowMode::Windowed),
        Setting::RenderScale(RenderScale::Percent70),
        Setting::WindowSize(WindowSize::Custom(1111, 777)),
        Setting::FontScale(FontScale::Percent130),
        Setting::ReduceMotion(ReduceMotion::On),
        Setting::Colourblind(true),
        Setting::FpsMonitor(true),
        // Applying a level turns the sound back on, so this comes after them.
        Setting::Muted(true),
    ] {
        changed.apply(setting);
    }
    changed.analytics_answered = true;
    changed.effort = Some(7);
    changed.calibrated_effort = Some(5);
    changed.calibrated_brand = Some("Apple M4 Max".to_owned());
    changed.calibrated_cores = Some(16);
    // A new key bound to Draw, then Untap all's key bound to Draw, which leaves Untap all with
    // none: both kinds of entry are saved.
    let (_, draw) = commands::command("library.draw").expect("a command");
    let mut bindings = Bindings::from_input(&changed.input);
    bindings.bind(draw, "Cmd+Shift+F9", true);
    let (_, untap) = commands::command("table.untap_all").expect("a command");
    let own = untap.key.expect("a key").mac;
    bindings.bind(draw, own, true);
    changed.input = bindings.into_input();
    let keyboard = &mut changed.input.keyboard;
    keyboard.insert("inspect".to_owned(), Some("F2".to_owned()));
    keyboard.insert("a_later_action".to_owned(), None);
    (changed.input.controller).insert("cancel".to_owned(), Some("start".to_owned()));
    changed
}
