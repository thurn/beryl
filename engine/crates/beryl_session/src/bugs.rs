//! Bug reports: what the player saw, what they say went wrong, and everything needed to put
//! the game back where it was. The UI's bug button sends a [`BugReport`]; [`write`] makes a
//! folder for it under [`dir`]:
//!
//! - `report.md`: front matter (`status: open`, the game's seed, turn and decision, the build)
//!   and the description, the screenshot, and how to reproduce it;
//! - `screenshot.png`, the region the player chose, and `window.png`, the whole window;
//! - `replay.json`, the game's replay file as of its latest decision, which reproduces it bit
//!   for bit (`just review replay.json --turn N`);
//! - `view.json`, the latest view the session emitted;
//! - `fixture.json`, the latest game updates the client received, in the recording format;
//! - `ui.json`, the page and the UI's own log: its commands, events, errors and console;
//! - `journal.jsonl`, the latest records of the process's [`journal`].
//!
//! A report from spec inspection names its moment ([`SpecMoment`]): the front
//! matter's `spec`, and the commands that show it again under Reproduce. [`open_by_card`]
//! counts the open ones by card, for the spec index.
//!
//! the client reports carry a `client_run` field so their tickets can share an epic even when
//! filed after the app exits. `by bugs` lists the reports, files their tickets and marks them
//! done. The `bugfix` skill describes how workers handle filed reports.

pub mod archive;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub mod filing;
mod markdown;
mod playground;
pub use playground::PlaygroundExample;

use markdown::{Game, Markdown, markdown, region_note};

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::ipc::{CHOOSE, Fixture, FixtureMessage, GAME_UPDATE, Platform, SET_STOPS};
use crate::journal::{self, Level};
use crate::{GameUpdate, SessionError, Sessions};

/// How many journal records a report copies.
const JOURNAL_RECORDS: usize = 2000;

/// The UI's report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BugReport {
    /// What the player says went wrong.
    pub description: String,
    /// The player reports a questionable play of the AI's, for incident analysis: the report
    /// carries the agent's latest searches.
    pub ai: bool,
    /// The app's snapshot of the window as the player froze it (`capture_window`), which the
    /// app turns into the report's images ([`Images`]); none in a browser.
    pub snapshot: Option<u32>,
    /// Where the region lies in the window, in CSS pixels.
    pub region: Option<Region>,
    pub page: PageInfo,
    /// The client log.
    pub ui_log: Value,
    /// The latest game updates the UI received, oldest first.
    pub updates: Vec<Value>,
    /// The spec moment recorded by the report writer.
    #[serde(skip)]
    pub spec: Option<SpecMoment>,
    /// Whether the report concerns the spec viewer itself.
    #[serde(skip)]
    pub spec_viewer: bool,
    /// The manual table active when the report was saved, if any.
    #[serde(skip)]
    pub manual: Option<ManualTable>,
    /// The card's playground example the report was saved during, if any.
    #[serde(skip)]
    pub playground: Option<PlaygroundExample>,
}

/// One seat's deck at a manual table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManualDeck {
    pub seat: u8,
    pub name: Option<String>,
    pub main_cards: u32,
    pub side_cards: u32,
}

/// The manual table recorded in place of any earlier engine game.
#[derive(Clone, Debug, PartialEq)]
pub struct ManualTable {
    /// `"solo"`, `"hosted"`, or `"joined"`.
    pub kind: String,
    pub update: Option<GameUpdate>,
    pub decks: Vec<ManualDeck>,
    /// Whether `table.jsonl` was attached and can reopen this table directly.
    pub reopenable: bool,
}

/// A moment of a card's spec, seen from one seat: `/specs/<card>/<moment>/<view>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecMoment {
    /// The card's slug: `currency-converter`.
    pub card: String,
    pub moment: String,
    /// `yours` or `theirs`.
    pub view: String,
}

impl SpecMoment {
    /// Parses the front matter's `spec`: `<card>/<moment>/<view>`.
    pub fn parse(field: &str) -> Option<SpecMoment> {
        let mut parts = field.trim().splitn(3, '/');
        let (card, moment, view) = (parts.next()?, parts.next()?, parts.next()?);
        (!card.is_empty() && !moment.is_empty() && !view.is_empty()).then(|| SpecMoment {
            card: card.to_owned(),
            moment: moment.to_owned(),
            view: view.to_owned(),
        })
    }
}

impl std::fmt::Display for SpecMoment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}/{}", self.card, self.moment, self.view)
    }
}

/// A rectangle of the window, in CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Region {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The page the report came from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    pub url: String,
    /// The window's size in CSS pixels, and device pixels to one.
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}

/// A report's images, as PNGs: the region the player chose, and the whole window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Images {
    pub screenshot: Option<Vec<u8>>,
    pub window: Option<Vec<u8>>,
}

/// The open reports (not done) about spec moments, counted by card slug.
pub fn open_by_card(dir: &Path) -> std::collections::BTreeMap<String, usize> {
    let mut counts = std::collections::BTreeMap::new();
    for (moment, count) in open_by_moment(dir) {
        if let Some(spec) = SpecMoment::parse(&moment) {
            *counts.entry(spec.card).or_default() += count;
        }
    }
    counts
}

/// Open report counts by stable card/moment/seat, across viewer reloads.
pub fn open_by_moment(dir: &Path) -> std::collections::BTreeMap<String, usize> {
    let mut counts = std::collections::BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return counts;
    };
    for entry in entries.flatten() {
        if entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path().join("report.md")) else {
            continue;
        };
        let field = |key: &str| {
            text.lines()
                .skip(1)
                .take_while(|l| *l != "---")
                .find_map(|l| l.strip_prefix(key)?.strip_prefix(':').map(str::trim))
        };
        if field("status") == Some("done") {
            continue;
        }
        if let Some(spec) = field("spec").and_then(SpecMoment::parse) {
            *counts.entry(spec.to_string()).or_default() += 1;
        }
    }
    counts
}

/// Where a report was written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BugSaved {
    pub id: String,
    /// Its folder.
    pub path: String,
}

/// The UI's records for the journal ([`crate::ipc::UI_LOG`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiLogRequest {
    pub entries: Vec<UiLogEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiLogEntry {
    pub level: Level,
    pub message: String,
    pub data: Value,
}

/// Journals the UI's records under the source `ui`.
pub fn ui_log(request: UiLogRequest) {
    for entry in request.entries {
        journal::record(entry.level, "ui", entry.message, entry.data);
    }
}

/// The app's default report folder when it chooses one at startup ([`set_dir`]).
static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Sets the default report folder for phones and named app profiles at startup.
pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// Where reports go: `$BERYL_BUGS`, else the folder [`set_dir`] set, else the app's data
/// directory's `bugs` (`~/Library/Application Support/ca.thurn.beryl/bugs`, or on Windows
/// `%APPDATA%\ca.thurn.beryl\bugs`), wherever the report came from.
pub fn dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("BERYL_BUGS") {
        return PathBuf::from(dir);
    }
    if let Some(dir) = DIR.get() {
        return dir.clone();
    }
    if cfg!(windows)
        && let Some(appdata) = std::env::var_os("APPDATA")
    {
        return PathBuf::from(appdata).join("ca.thurn.beryl").join("bugs");
    }
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join("Library/Application Support/ca.thurn.beryl/bugs")
}

/// The operating system and optional device and app launch that a report came from.
#[derive(Clone)]
pub struct Environment {
    pub platform: Platform,
    pub device: Option<Device>,
    /// Identifies a launch of the client across games and reports.
    pub client_run: Option<uuid::Uuid>,
}

impl Environment {
    pub const fn current() -> Self {
        Self {
            platform: Platform::current(),
            device: None,
            client_run: None,
        }
    }

    /// Starts a report environment for one launch of the client.
    pub fn for_client_run() -> Self {
        Self {
            client_run: Some(uuid::Uuid::new_v4()),
            ..Self::current()
        }
    }
}

#[derive(Clone)]
pub struct Device {
    pub os: String,
    pub model: String,
    pub simulator: bool,
}

/// A file a client adds to its report beyond those [`write`] makes: the client's element tree
/// and frame log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attached {
    /// The file's name in the report's folder.
    pub name: String,
    pub bytes: Vec<u8>,
    /// What it holds, for the report's list of files.
    pub note: String,
}

/// Writes `report` into a new folder under `dir`, with its `images` and what `sessions` knows
/// of the game.
pub fn write(
    dir: &Path,
    report: &BugReport,
    images: &Images,
    sessions: &Sessions,
    environment: &Environment,
) -> Result<BugSaved, SessionError> {
    write_attached(dir, report, images, &[], sessions, environment)
}

/// [`write`], with the `attached` files beside the rest, in the folder before it is published.
/// A failure is reported as a failed write of kind `bug` and returned.
pub fn write_attached(
    dir: &Path,
    report: &BugReport,
    images: &Images,
    attached: &[Attached],
    sessions: &Sessions,
    environment: &Environment,
) -> Result<BugSaved, SessionError> {
    write_report(dir, report, images, attached, sessions, environment)
        .inspect_err(|error| journal::write_failed("bug", error))
}

#[allow(clippy::too_many_lines)] // A block per file the report holds.
fn write_report(
    dir: &Path,
    report: &BugReport,
    images: &Images,
    attached: &[Attached],
    sessions: &Sessions,
    environment: &Environment,
) -> Result<BugSaved, SessionError> {
    let now = SystemTime::now();
    let title = title(&report.description);
    let id = format!(
        "{}-{}-{}",
        stamp(now),
        uuid::Uuid::new_v4().simple(),
        slug(&title)
    );
    std::fs::create_dir_all(dir).map_err(SessionError::io(dir))?;
    // Publish the folder only when the report is complete, so export and filing never see
    // partially written evidence.
    // The folder is hidden (`.tmp-incomplete-`) until it is renamed into place, which the
    // archive reader skips, so a crash leaves no half report that looks like a real one.
    let staging = tempfile::Builder::new()
        .prefix(".tmp-incomplete-")
        .tempdir_in(dir)
        .map_err(SessionError::io(dir))?;
    let folder = staging.path();
    let destination = dir.join(&id);
    let put = |name: &str, bytes: &[u8]| {
        let path = folder.join(name);
        std::fs::write(&path, bytes).map_err(SessionError::io(&path))
    };

    let mut files: Vec<(&str, String)> = Vec::new();
    if let Some(png) = &images.screenshot {
        put("screenshot.png", png)?;
        files.push(("screenshot.png", region_note(report)));
    }
    if let Some(png) = &images.window {
        put("window.png", png)?;
        files.push(("window.png", "the whole window, frozen".to_owned()));
    }
    let (replay, moves, current) = if let Some(manual) = &report.manual {
        (None, Vec::new(), manual.update.clone())
    } else {
        (
            sessions.current_replay(),
            sessions.agent_moves(),
            sessions.current(),
        )
    };
    if let Some(replay) = &replay {
        put("replay.json", pretty(replay).as_bytes())?;
        files.push((
            "replay.json",
            format!(
                "seed {}, {} against `{}`, {} log entries: reproduces the game",
                replay.seed,
                if replay.human == 0 { "P0" } else { "P1" },
                replay.opponent,
                replay.log.len()
            ),
        ));
    }
    if !moves.is_empty() {
        put("searches.json", pretty(&moves).as_bytes())?;
        files.push((
            "searches.json",
            format!(
                "the agent's latest {} decisions, each with its candidates and the search behind it as the game ran it",
                moves.len()
            ),
        ));
    }
    if let Some(update) = &current {
        put("view.json", pretty(update).as_bytes())?;
        files.push((
            "view.json",
            "the latest view the session emitted".to_owned(),
        ));
    }
    if !report.updates.is_empty() {
        put("fixture.json", pretty(&fixture(&report.updates)).as_bytes())?;
        files.push((
            "fixture.json",
            format!(
                "the UI's latest {} views, as a UI fixture",
                report.updates.len()
            ),
        ));
    }
    for file in attached {
        put(&file.name, &file.bytes)?;
        files.push((&file.name, file.note.clone()));
    }
    put(
        "ui.json",
        pretty(&json!({ "page": report.page, "region": report.region, "log": report.ui_log }))
            .as_bytes(),
    )?;
    files.push((
        "ui.json",
        "the page, and the UI's commands, events, errors and console".to_owned(),
    ));
    journal::info(
        "bugs",
        "report written",
        json!({ "id": id, "path": destination, "title": title }),
    );
    let mut lines = String::new();
    for record in journal::recent(JOURNAL_RECORDS) {
        // A record that does not serialize is left out of the copy.
        if let Ok(line) = serde_json::to_string(&record) {
            lines.push_str(&line);
            lines.push('\n');
        }
    }
    put("journal.jsonl", lines.as_bytes())?;
    files.push((
        "journal.jsonl",
        match journal::path() {
            Some(path) => format!(
                "the journal's latest records; all of it is in `{}`",
                path.display()
            ),
            None => "the journal's latest records".to_owned(),
        },
    ));

    let game = Game::of(
        current.as_ref().map(|u| &u.view.status),
        current.as_ref(),
        replay.as_ref(),
    );
    let publish = |counts| {
        let markdown = markdown(&Markdown {
            id: &id,
            title: &title,
            created: &journal::utc(now),
            environment,
            report,
            moves: &moves,
            screenshot: images.screenshot.is_some(),
            game: &game,
            files: &files,
            counts,
        });
        put("report.md", markdown.as_bytes())?;
        std::fs::rename(folder, &destination).map_err(SessionError::io(&destination))?;
        Ok(BugSaved {
            id,
            path: destination.display().to_string(),
        })
    };
    match &sessions.ledger {
        Some(ledger) => ledger.publish(replay.as_ref().map(|r| r.opponent.as_str()), publish),
        None => publish(None),
    }
}

/// The views as a UI fixture: each a `game-update` event, with the answers the fixture
/// transport plays on with.
fn fixture(updates: &[Value]) -> Fixture {
    let mut messages = vec![
        FixtureMessage::response(CHOOSE, &()),
        FixtureMessage::response(SET_STOPS, &()),
    ];
    messages.extend(updates.iter().map(|payload| FixtureMessage::Event {
        event: GAME_UPDATE.to_owned(),
        payload: payload.clone(),
    }));
    Fixture { messages }
}

/// The report's title: its description's first line, cut to 80 characters.
fn title(description: &str) -> String {
    let line = description.trim().lines().next().unwrap_or("").trim();
    if line.is_empty() {
        return "Untitled bug".to_owned();
    }
    let mut title: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        title.push('…');
    }
    title
}

/// The description under its title: without its first line where that is the title whole.
fn body<'a>(title: &str, description: &'a str) -> &'a str {
    let description = description.trim();
    match description.split_once('\n') {
        Some((first, rest)) if first.trim() == title => rest.trim(),
        None if description == title => "",
        _ => description,
    }
}

/// A few words of `title`, lowercase and hyphenated, for a folder name.
fn slug(title: &str) -> String {
    let mut slug = String::new();
    for word in title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        if slug.len() + word.len() > 40 {
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&word.to_ascii_lowercase());
    }
    if slug.is_empty() {
        "bug".to_owned()
    } else {
        slug
    }
}

/// `t` as UTC `YYYYMMDD-HHMMSS`, which sorts.
fn stamp(t: SystemTime) -> String {
    let secs = t
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (date, s) = journal::civil(secs);
    format!(
        "{}-{:02}{:02}{:02}",
        date.replace('-', ""),
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

/// The commit the app was built from, as its build script found it ([`set_build_commit`]).
static BUILD_COMMIT: OnceLock<String> = OnceLock::new();

/// Records the commit the running program was built from, for a report run from no checkout
/// (a bundled app).
pub fn set_build_commit(commit: &str) {
    let _ = BUILD_COMMIT.set(commit.to_owned());
}

/// The commit this runs from, and whether its checkout had uncommitted changes. Under
/// `cargo run` (`just dev`, the CLI), git says, of the checkout that built it; else the
/// commit the build recorded, which ends in `-dirty` when its tree had uncommitted changes,
/// as a replay's commit does.
pub(crate) fn commit() -> (String, bool) {
    let built = || {
        let commit = BUILD_COMMIT.get().map_or("unknown", String::as_str);
        let clean = commit.strip_suffix("-dirty");
        (clean.unwrap_or(commit).to_owned(), clean.is_some())
    };
    let Some(dir) = std::env::var_os("CARGO_MANIFEST_DIR") else {
        return built();
    };
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(&dir)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    let Some(head) = git(&["rev-parse", "HEAD"]) else {
        return built();
    };
    let dirty =
        git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    (head, dirty)
}

fn pretty(value: &impl Serialize) -> String {
    serde_json::to_string_pretty(value).expect("a report's parts serialize")
}

#[cfg(test)]
mod tests {
    use beryl_engine::CardTable;

    use super::*;

    /// The reports under test are written without a game, so the table has no cards.
    static NO_CARDS: CardTable = CardTable::new(&[]);

    #[test]
    fn titles_and_slugs() {
        assert_eq!(
            title("\n  Arrow jumps: on block\nmore"),
            "Arrow jumps: on block"
        );
        assert_eq!(slug("Arrow jumps: on block"), "arrow-jumps-on-block");
        assert_eq!(slug("!!!"), "bug");
        assert_eq!(title(""), "Untitled bug");
        assert_eq!(body("Arrow jumps", "Arrow jumps\non block"), "on block");
        assert_eq!(body("Arrow jumps", "Arrow jumps"), "");
        let long = "x".repeat(90);
        assert_eq!(body(&title(&long), &long), long);
    }

    #[test]
    fn writes_a_report_without_a_game() {
        let dir = std::env::temp_dir().join(format!("beryl-bugs-{}", std::process::id()));
        let sessions = Sessions::new(&NO_CARDS, None, |_| {});
        let report = BugReport {
            description: "The button: it vanished\nafter I clicked".to_owned(),
            ai: true,
            snapshot: None,
            region: Some(Region {
                x: 1.0,
                y: 2.0,
                width: 30.0,
                height: 40.0,
            }),
            page: PageInfo {
                url: "http://localhost/#/game".to_owned(),
                width: 1440.0,
                height: 900.0,
                scale: 2.0,
            },
            ui_log: json!([]),
            updates: vec![json!({ "session": 1 })],
            spec: None,
            spec_viewer: false,
            manual: None,
            playground: None,
        };
        let images = Images {
            screenshot: Some(b"hi".to_vec()),
            window: None,
        };
        let environment = Environment {
            platform: Platform::Ios,
            device: Some(Device {
                os: "26.5".to_owned(),
                model: "iPhone18,3".to_owned(),
                simulator: true,
            }),
            client_run: None,
        };
        let tree = Attached {
            name: "tree.txt".to_owned(),
            bytes: b"layer".to_vec(),
            note: "the element tree".to_owned(),
        };
        let saved =
            write_attached(&dir, &report, &images, &[tree], &sessions, &environment).unwrap();
        let folder = PathBuf::from(&saved.path);
        assert!(saved.id.ends_with("-the-button-it-vanished"));
        assert_eq!(std::fs::read(folder.join("tree.txt")).unwrap(), b"layer");
        let md = std::fs::read_to_string(folder.join("report.md")).unwrap();
        assert!(md.starts_with("---\nid: "));
        assert!(md.contains("title: \"The button: it vanished\""));
        assert!(md.contains("status: open\n"));
        assert!(md.contains("kind: ai\n"));
        assert!(
            md.contains("platform: ios\nos: \"26.5\"\nmodel: \"iPhone18,3\"\nsimulator: true\n")
        );
        assert!(md.contains("## The AI's latest decisions"));
        assert!(md.contains("tree.txt"), "the attached file is listed");
        assert!(md.contains("![What the player saw](screenshot.png)"));
        assert_eq!(std::fs::read(folder.join("screenshot.png")).unwrap(), b"hi");
        let fixture: Fixture =
            serde_json::from_str(&std::fs::read_to_string(folder.join("fixture.json")).unwrap())
                .unwrap();
        assert_eq!(fixture.messages.len(), 3);
        assert!(folder.join("journal.jsonl").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn spec_notes_name_their_moment_and_are_counted_while_open() {
        let dir = std::env::temp_dir().join(format!("beryl-spec-bugs-{}", std::process::id()));
        let sessions = Sessions::new(&NO_CARDS, None, |_| {});
        let note = |description: &str| BugReport {
            description: description.to_owned(),
            ai: false,
            snapshot: None,
            region: None,
            page: PageInfo {
                url: "/specs/llanowar-elves/tap/theirs".to_owned(),
                width: 0.0,
                height: 0.0,
                scale: 1.0,
            },
            ui_log: json!([]),
            updates: Vec::new(),
            spec: SpecMoment::parse("llanowar-elves/tap/theirs"),
            spec_viewer: false,
            manual: None,
            playground: None,
        };
        let first = write(
            &dir,
            &note("Mana never shows"),
            &Images::default(),
            &sessions,
            &Environment::current(),
        )
        .unwrap();
        let viewer_note = BugReport {
            spec_viewer: true,
            page: PageInfo {
                url: "/specs/llanowar-elves#tap-theirs".to_owned(),
                width: 1280.0,
                height: 800.0,
                scale: 2.0,
            },
            ..note("Arrow is wrong")
        };
        let viewer = write(
            &dir,
            &viewer_note,
            &Images::default(),
            &sessions,
            &Environment::current(),
        )
        .unwrap();
        let viewer_md =
            std::fs::read_to_string(PathBuf::from(viewer.path).join("report.md")).unwrap();
        assert!(viewer_md.contains("kind: spec-viewer\n"));
        assert!(viewer_md.contains(&format!("platform: {}\n", Platform::current().as_str())));
        assert!(!viewer_md.contains("\nsimulator:"));
        assert!(viewer_md.contains("spec: llanowar-elves/tap/theirs\n"));
        assert!(viewer_md.contains("viewport: 1280×800 CSS px at 2× scale\n"));
        assert!(viewer_md.contains("/specs/llanowar-elves#tap-theirs"));
        let md = std::fs::read_to_string(PathBuf::from(&first.path).join("report.md")).unwrap();
        assert!(md.contains("spec: llanowar-elves/tap/theirs\n"));
        assert!(md.contains("`just client spec llanowar-elves tap`"));
        assert_eq!(open_by_card(&dir).get("llanowar-elves"), Some(&2));
        assert_eq!(
            open_by_moment(&dir).get("llanowar-elves/tap/theirs"),
            Some(&2)
        );
        let report = PathBuf::from(&first.path).join("report.md");
        std::fs::write(&report, md.replace("status: open", "status: done")).unwrap();
        assert_eq!(open_by_card(&dir).get("llanowar-elves"), Some(&1));
        assert_eq!(
            open_by_moment(&dir).get("llanowar-elves/tap/theirs"),
            Some(&1)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn non_reopenable_manual_table_says_no_replay_exists() {
        let dir = std::env::temp_dir().join(format!("beryl-manual-bugs-{}", std::process::id()));
        let sessions = Sessions::new(&NO_CARDS, None, |_| {});
        let report = BugReport {
            description: "Joined table bug".to_owned(),
            ai: false,
            snapshot: None,
            region: None,
            page: PageInfo {
                url: "client".to_owned(),
                width: 1280.0,
                height: 800.0,
                scale: 1.0,
            },
            ui_log: json!([]),
            updates: Vec::new(),
            spec: None,
            spec_viewer: false,
            playground: None,
            manual: Some(ManualTable {
                kind: "joined".to_owned(),
                update: None,
                decks: vec![ManualDeck {
                    seat: 0,
                    name: Some("WU Control".to_owned()),
                    main_cards: 60,
                    side_cards: 15,
                }],
                reopenable: false,
            }),
        };
        let saved = write(
            &dir,
            &report,
            &Images::default(),
            &sessions,
            &Environment::current(),
        )
        .unwrap();
        let folder = PathBuf::from(&saved.path);
        assert!(!folder.join("replay.json").exists());
        let md = std::fs::read_to_string(folder.join("report.md")).unwrap();
        assert!(md.contains("table: \"joined\"\n"));
        assert!(md.contains("deck: \"WU Control (60 main, 15 side)\"\n"));
        assert!(md.contains("No replay exists for this joined manual table"));
        assert!(!md.contains("just review"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
