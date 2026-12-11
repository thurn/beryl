//! Every recording The client's tests and tools read: each fixture in `data/client/fixtures.json` and each
//! card spec moment, as the session's messages to one seat, read from the pack for the present
//! sources (see [`crate::pack`]). This crate does not play the engine: the `record` program
//! (`vellum_record`) builds a missing pack with [`build`], and a read of a missing one fails
//! with a message that starts with [`MISSING`].
//!
//! The pack is read into memory whole on that first call, and each recording's messages are
//! parsed once, on the first request for them.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use app_client::driver::{Page, Recording};
use kit_base::data::profiles::SizeClass;
use kit_ui::input::Size;
use serde::Deserialize;
use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
use vellum_protocol::Seat;
use vellum_protocol::ipc::{self, FixtureMessage};
use vellum_protocol::prompt::Purpose;
use vellum_protocol::protocol::Side;

use crate::pack::{self, Entry, Recorder};
use crate::stress::Board;
use crate::{pages, screens, stories};

/// The fixture definitions, relative to the repository root.
pub const FIXTURE_DEFINITIONS: &str = "data/client/fixtures.json";

/// One recording, as `just client list` shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// A fixture's name, or a card spec moment's as `<card>/<moment>`.
    pub name: String,
    /// The seat its messages are sent to.
    pub seat: Seat,
    /// How long it plays on its own clock with no action taken, in milliseconds: until the
    /// table rests after its last view. None if it could not be recorded, or played.
    pub length_ms: Option<u64>,
    /// How many views it holds.
    pub views: u32,
    /// Why it could not be recorded, if it could not.
    pub failure: Option<String>,
}

/// The messages of the recording `name` as `seat` is sent them.
///
/// # Panics
///
/// When the pack cannot be built or read, when no recording is named `name` for `seat`, or
/// when it could not be recorded: each says why.
#[must_use]
pub fn messages(name: &str, seat: Seat) -> Arc<[FixtureMessage]> {
    find(name, seat).unwrap_or_else(|why| panic!("{why}"))
}

/// How many decoded recordings [`Opened`] keeps in memory at once. Interface tests play each
/// `(recording, seat)` across its windows together, so a small LRU cache avoids decoding the
/// same recording repeatedly while keeping corpus scans and multi-test processes bounded.
const MAX_CACHED: usize = 64;

#[derive(Default)]
struct ParsedCache {
    next_use: u64,
    entries: BTreeMap<usize, (u64, Arc<[FixtureMessage]>)>,
}

impl ParsedCache {
    fn get(&mut self, index: usize) -> Option<Arc<[FixtureMessage]>> {
        let entry = self.entries.get_mut(&index)?;
        self.next_use += 1;
        entry.0 = self.next_use;
        Some(Arc::clone(&entry.1))
    }

    fn insert(&mut self, index: usize, messages: Arc<[FixtureMessage]>) -> Arc<[FixtureMessage]> {
        if let Some(existing) = self.get(index) {
            return existing;
        }
        while self.entries.len() >= MAX_CACHED {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, (used, _))| *used)
                .map(|(&key, _)| key)
            else {
                break;
            };
            self.entries.remove(&oldest);
        }
        self.next_use += 1;
        self.entries
            .insert(index, (self.next_use, Arc::clone(&messages)));
        messages
    }
}

/// [`messages`], or why it cannot be had.
///
/// # Errors
///
/// When the pack cannot be built or read, when no recording is named `name` for `seat`, or
/// when it could not be recorded.
pub fn find(name: &str, seat: Seat) -> Result<Arc<[FixtureMessage]>, String> {
    let opened = opened()?;
    let at = entry_index(&opened.entries, name, seat)?;
    let parsed = || {
        opened
            .parsed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    if let Some(messages) = parsed().get(at) {
        return Ok(messages);
    }
    // Parsed with the lock released, so that the interface tests' threads parse different
    // recordings at once. Two threads may parse the same one; the first to finish keeps it.
    let messages: Arc<[FixtureMessage]> = pack::messages(&opened.entries[at])?.into();
    Ok(parsed().insert(at, messages))
}

/// Reads a recording whose decoded messages can be dropped when its page closes.
pub(crate) fn decode(name: &str, seat: Seat) -> Result<Recording, String> {
    let entries = entries()?;
    let at = entry_index(entries, name, seat)?;
    pack::messages(&entries[at]).map(Recording)
}

fn entry_index(entries: &[Entry<'_>], name: &str, seat: Seat) -> Result<usize, String> {
    entries
        .binary_search_by(|entry| (entry.name, entry.seat).cmp(&(name, seat.get())))
        .map_err(|_| missing(entries, name, seat))
}

/// The pack's entries in name and seat order, without decoding their messages.
pub(crate) fn entries() -> Result<&'static [Entry<'static>], String> {
    Ok(&opened()?.entries)
}

/// The name and seat of every recording, stress boards included, sorted by name and seat,
/// without playing any.
///
/// # Errors
///
/// When the pack cannot be built or read.
pub fn names() -> Result<Vec<(String, Seat)>, String> {
    let opened = opened()?;
    let mut names: Vec<(String, Seat)> = opened
        .entries
        .iter()
        .map(|entry| (entry.name.to_owned(), entry.seat()))
        .chain(Board::ALL.map(|board| (board.name().to_owned(), Seat::P0)))
        .chain(screens::ALIASES.map(|(name, _)| (name.to_owned(), Seat::P0)))
        .collect();
    names.sort_by(|a, b| (&a.0, a.1.get()).cmp(&(&b.0, b.1.get())));
    Ok(names)
}

/// The name of every recording, each once whatever seats it has, sorted: the list the testing
/// screen shows (`Input::Recordings`).
///
/// # Errors
///
/// When the pack cannot be built or read.
pub fn listed() -> Result<Vec<String>, String> {
    let mut names: Vec<String> = names()?.into_iter().map(|(name, _)| name).collect();
    names.dedup();
    Ok(names)
}

/// Whether a named scene is built by the inspector and has no entry in the recordings pack.
pub(crate) fn standalone(name: &str) -> bool {
    stories::recording_story(name).is_some() || name.starts_with(stories::PREFIX)
}

/// How many players sit at the table in the recording `name` sent to `seat`: the seats in its
/// first view. A scene the pack does not hold (a stress board, a screen or a story), a
/// recording that failed, and one with no view all count as two, the game every one of them
/// shows. Reads the messages without keeping them or building whole views, so that listing
/// the interface tests stays cheap.
#[must_use]
pub fn seats(name: &str, seat: Seat) -> usize {
    let Ok(entries) = entries() else {
        return 2;
    };
    entries
        .binary_search_by(|e| (e.name, e.seat).cmp(&(name, seat.get())))
        .ok()
        .and_then(|at| entries[at].messages.ok())
        .and_then(|deflated| miniz_oxide::inflate::decompress_to_vec(deflated).ok())
        .and_then(|json| serde_json::from_slice::<FirstSeats>(&json).ok())
        .and_then(|first| first.0)
        .unwrap_or(2)
}

/// Whether the layout profile that a window of `size` selects can seat every player of the
/// recording `name` sent to `seat`. A check that replays every recording in one window skips
/// those it cannot, because the table layout fails on more players than its profile's `seats`.
#[must_use]
pub fn seated_in(name: &str, seat: Seat, size: Size) -> bool {
    let most = crate::data::checkout_ref()
        .expect("layout profiles")
        .profiles
        .for_size(size)
        .seats;
    seats(name, seat) <= usize::from(most)
}

/// A guess at how long the recording `name` takes to play for `seat`, for running the longest
/// first: the size of its deflated messages, or the most for a stress board, whose battlefield
/// is at the engine's capacity. Zero when there is no such recording.
#[must_use]
pub fn weight(name: &str, seat: Seat) -> usize {
    if Board::parse(name).is_some() {
        return usize::MAX;
    }
    let Ok(opened) = opened() else {
        return 0;
    };
    opened
        .entries
        .binary_search_by(|e| (e.name, e.seat).cmp(&(name, seat.get())))
        .ok()
        .and_then(|at| opened.entries[at].messages.ok())
        .map_or(0, <[u8]>::len)
}

/// Every recording whose name starts with `prefix`, stress boards and screen recordings
/// included, sorted by name and seat, each with its length and number of views. Finding a
/// length plays the recording through the client, on as many threads as the machine has cores.
///
/// # Errors
///
/// When the pack cannot be built or read.
pub fn list(prefix: &str) -> Result<Vec<Listed>, String> {
    list_limit(prefix, None)
}

/// Like [`list`], but when `limit` is `Some(n)` only plays the first `n` sorted entries to
/// compute their lengths, leaving later entries with `length_ms: None` while keeping the full
/// sorted count and metadata.
pub(crate) fn list_limit(prefix: &str, limit: Option<usize>) -> Result<Vec<Listed>, String> {
    enum Candidate<'a> {
        Pack(&'a Entry<'a>),
        Made(&'static str),
    }
    impl Candidate<'_> {
        fn key(&self) -> (&str, u8) {
            match self {
                Self::Pack(entry) => (entry.name, entry.seat),
                Self::Made(name) => (name, Seat::P0.get()),
            }
        }
    }
    crate::data::checkout()?;
    let opened = opened()?;
    let mut candidates: Vec<Candidate<'_>> = opened
        .entries
        .iter()
        .filter(|entry| entry.name.starts_with(prefix))
        .map(Candidate::Pack)
        .chain(
            (Board::ALL.map(Board::name).into_iter())
                .chain(screens::ALIASES.map(|(name, _)| name))
                .filter(|name| name.starts_with(prefix))
                .map(Candidate::Made),
        )
        .collect();
    candidates.sort_by(|a, b| a.key().cmp(&b.key()));
    let measure = limit.map_or(candidates.len(), |max| max.min(candidates.len()));
    let pack_to_measure: Vec<(usize, &Entry)> = candidates[..measure]
        .iter()
        .enumerate()
        .filter_map(|(i, c)| match c {
            Candidate::Pack(entry) => Some((i, *entry)),
            Candidate::Made(_) => None,
        })
        .collect();
    // `each` keeps the default panic hook quiet, so a recording the client cannot play prints
    // no panic here; its tests say why.
    let lengths = crate::runner::each(&pack_to_measure, |(_, entry)| length(entry));
    let mut measured = vec![None; measure];
    for ((i, _), len) in pack_to_measure.into_iter().zip(lengths) {
        measured[i] = len;
    }
    let mut listed = Vec::with_capacity(candidates.len());
    for (i, candidate) in candidates.into_iter().enumerate() {
        match candidate {
            Candidate::Pack(entry) => listed.push(Listed {
                name: entry.name.to_owned(),
                seat: entry.seat(),
                length_ms: if i < measure { measured[i] } else { None },
                views: entry.views,
                failure: entry.messages.err().map(str::to_owned),
            }),
            Candidate::Made(name) if i < measure => listed.push(listed_made(name)),
            Candidate::Made(name) => listed.push(Listed {
                name: name.to_owned(),
                seat: Seat::P0,
                length_ms: None,
                views: 0,
                failure: None,
            }),
        }
    }
    Ok(listed)
}

/// The stress board or screen recording `name`, which is seen from the first seat only.
pub(crate) fn listed_made(name: &str) -> Listed {
    let playing = pages::page(name, Side::YOU, SizeClass::Regular, LENGTH_WINDOW);
    let (views, length_ms, failure) = match playing {
        Ok(mut page) => {
            let moments = page.moments();
            let views = moments
                .iter()
                .filter(|(moment, _)| matches!(moment, app_client::driver::Name::View(_)))
                .count();
            let length = moments.last().map(|(_, at)| at.0 / 1_000_000);
            (u32::try_from(views).unwrap_or(u32::MAX), length, None)
        }
        Err(why) => (0, None, Some(why)),
    };
    Listed {
        name: name.to_owned(),
        seat: Seat::P0,
        length_ms,
        views,
        failure,
    }
}

/// The window a recording's length is found in.
const LENGTH_WINDOW: Size = Size {
    width: 1440.0,
    height: 900.0,
};

/// How long `entry` plays with no action taken, in milliseconds, on the desktop layout.
fn length(entry: &Entry) -> Option<u64> {
    let messages = pack::messages(entry).ok()?;
    let recording = Recording(messages);
    // A recording the client cannot play has no length; its tests say why.
    std::panic::catch_unwind(|| {
        let mut page = Page::new(
            crate::data::checkout().ok()?,
            recording.into(),
            Side::YOU,
            LENGTH_WINDOW,
        )
        .ok()?;
        page.moments().last().map(|(_, at)| at.0 / 1_000_000)
    })
    .ok()
    .flatten()
}

/// The pack for the present sources, built first if it is missing, as read on the first call.
struct Opened {
    entries: Vec<Entry<'static>>,
    /// Recently decoded recordings, by their index in `entries`.
    parsed: Mutex<ParsedCache>,
}

fn opened() -> Result<&'static Opened, String> {
    static OPENED: OnceLock<Result<Opened, String>> = OnceLock::new();
    OPENED.get_or_init(open).as_ref().map_err(Clone::clone)
}

/// How a read of a missing pack's error begins.
pub const MISSING: &str = "the recordings pack for the present sources is missing";

/// The status `client` and `client-render` exit with when the pack is missing, so that `just client`
/// builds it and runs the command again.
pub const MISSING_STATUS: u8 = 3;

/// The status to exit with for the error `message`: [`MISSING_STATUS`] when it says the pack
/// is missing, else `otherwise`.
#[must_use]
pub fn status(message: &str, otherwise: u8) -> u8 {
    if message.contains(MISSING) {
        MISSING_STATUS
    } else {
        otherwise
    }
}

/// The environment variable selecting a pack made by `record` for a local command.
pub const PACK_ENV: &str = "VELLUM_CLIENT_PACK";

/// The path of the corpus pack for the present sources, whether or not it has been built.
fn current() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os(PACK_ENV) {
        return Ok(path.into());
    }
    let hash = pack_hash(&[])?;
    Ok(pack::path(&pack::cache_dir(), &hash))
}

fn pack_hash(selection: &[String]) -> Result<String, String> {
    let (root, files) = pack_sources(selection)?;
    pack::sources::selection_hash(&root, &files, selection)
}

fn pack_sources(selection: &[String]) -> Result<(PathBuf, Vec<PathBuf>), String> {
    let root = root();
    let mut files = pack::sources::sources(&root)?;
    if selection.is_empty() {
        files.push(crate::corpus::PATH.into());
    }
    Ok((root, files))
}

/// Builds the selected pack with `recorder` if it is missing. An empty selection
/// identifies the checked-in corpus pack used by default.
///
/// # Errors
///
/// When the sources cannot be read or the pack cannot be written.
pub fn build(selection: &[String], recorder: &dyn Recorder) -> Result<PathBuf, String> {
    let (root, files) = pack_sources(selection)?;
    let hash = pack::sources::selection_hash(&root, &files, selection)?;
    let dir = pack::cache_dir();
    // The inputs, which read every file again, matter only to a build.
    let inputs = if pack::path(&dir, &hash).is_file() {
        None
    } else {
        Some(pack::sources::inputs(&root, &files, selection)?)
    };
    pack::ensure_reusing(&dir, &hash, inputs.as_ref(), recorder)
}

fn open() -> Result<Opened, String> {
    let path = current()?;
    if !path.is_file() {
        return Err(format!(
            "{MISSING} ({}); `just client record` builds it",
            path.display()
        ));
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    // So that other worktrees' builds keep this pack while this process and its siblings use
    // it.
    pack::mark_used(&path);
    // Kept for the life of the process, so that entries can borrow their names and messages.
    let bytes: &'static [u8] = Vec::leak(bytes);
    let entries = pack::read(bytes).map_err(|why| format!("{}: {why}", path.display()))?;
    Ok(Opened {
        entries,
        parsed: Mutex::new(ParsedCache::default()),
    })
}

/// The checkout the tool is running in, or the checkout it was built from when run elsewhere.
/// Ignite can reuse a binary built in another worktree, whose source path is still embedded in it.
pub fn root() -> PathBuf {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        std::env::current_dir()
            .ok()
            .and_then(|directory| {
                directory
                    .ancestors()
                    .find(|ancestor| ancestor.join(FIXTURE_DEFINITIONS).is_file())
                    .map(Path::to_path_buf)
            })
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."))
    })
    .clone()
}

/// Why no recording is named `name` for `seat`: the seats it has, or the five nearest names.
fn missing(entries: &[Entry], name: &str, seat: Seat) -> String {
    let seats: Vec<&str> = entries
        .iter()
        .filter(|e| e.name == name)
        .map(|e| if e.seat == 0 { "P0" } else { "P1" })
        .collect();
    if !seats.is_empty() {
        return format!(
            "the recording {name:?} is not recorded for {seat:?}, only for {}",
            seats.join(" and ")
        );
    }
    let mut names: Vec<&str> = entries.iter().map(|e| e.name).collect();
    names.dedup();
    names.sort_by_key(|n| distance(n, name));
    names.truncate(5);
    format!(
        "no recording is named {name:?}; the nearest are {}",
        names.join(", ")
    )
}

/// The edit distance between `a` and `b`, by characters.
#[must_use]
pub fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (diagonal + usize::from(ca != cb))
                .min(row[j] + 1)
                .min(above + 1);
            diagonal = above;
        }
    }
    row[b.len()]
}

/// The prompt purposes a recording in the pack shows, with its name, seat, and deflated byte
/// weight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingPurposes {
    pub name: String,
    pub seat: Seat,
    pub weight: usize,
    pub purposes: Vec<Purpose>,
}

/// The prompt purposes each valid recording in the pack shows, without caching the parsed
/// messages or deserializing full game views.
///
/// # Errors
///
/// When the pack cannot be built or read.
pub fn prompt_purposes() -> Result<Vec<RecordingPurposes>, String> {
    let entries = entries()?;
    let per_entry = crate::runner::each(entries, |entry| {
        let deflated = entry.messages.ok()?;
        let json = miniz_oxide::inflate::decompress_to_vec(deflated).ok()?;
        let purposes = parse_prompt_purposes(&json).ok()?;
        Some(RecordingPurposes {
            name: entry.name.to_owned(),
            seat: entry.seat(),
            weight: deflated.len(),
            purposes,
        })
    });
    Ok(per_entry.into_iter().flatten().collect())
}

#[derive(Deserialize)]
struct RawUpdate {
    view: RawView,
}

#[derive(Deserialize)]
struct RawView {
    status: RawStatus,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum RawStatus {
    Deciding {
        decision: RawDecision,
    },
    Thinking,
    Free,
    Playing,
    Stopped,
    Over {
        #[serde(rename = "outcome")]
        _outcome: IgnoredAny,
    },
}

#[derive(Deserialize)]
struct RawDecision {
    prompt: RawPrompt,
}

#[derive(Deserialize)]
struct RawPrompt {
    purpose: String,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum RawClickReply {
    Open { prompt: RawPrompt },
    Answered,
}

fn find_purpose(name: &str) -> Option<Purpose> {
    Purpose::ALL.iter().copied().find(|p| p.name() == name)
}

struct MessageList(Vec<Purpose>);

impl<'de> Deserialize<'de> for MessageList {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SeqVisitor;
        impl<'de> Visitor<'de> for SeqVisitor {
            type Value = MessageList;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a sequence of fixture messages")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut purposes = Vec::new();
                while let Some(msg) = seq.next_element::<RawMessage>()? {
                    if let Some(purpose) = msg.0 {
                        purposes.push(purpose);
                    }
                }
                Ok(MessageList(purposes))
            }
        }
        deserializer.deserialize_seq(SeqVisitor)
    }
}

struct RawMessage(Option<Purpose>);

impl<'de> Deserialize<'de> for RawMessage {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct MapVisitor;
        impl<'de> Visitor<'de> for MapVisitor {
            type Value = RawMessage;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a fixture message")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut is_game_update = None;
                let mut is_click_response = None;
                let mut purpose = None;
                while let Some(key) = map.next_key::<&str>()? {
                    match key {
                        "event" => {
                            let event: &str = map.next_value()?;
                            is_game_update = Some(event == ipc::GAME_UPDATE);
                        }
                        "command" => {
                            let command: &str = map.next_value()?;
                            is_click_response = Some(command == ipc::CLICK);
                        }
                        "payload" if is_game_update == Some(true) => {
                            let update: RawUpdate = map.next_value()?;
                            if let RawStatus::Deciding { decision } = update.view.status {
                                purpose = find_purpose(&decision.prompt.purpose);
                            }
                        }
                        "payload" if is_game_update.is_none() => {
                            // Fallback if `payload` ever appeared before `event`.
                            let value: serde_json::Value = map.next_value()?;
                            if let Ok(update) = vellum_protocol::GameUpdate::deserialize(value)
                                && let vellum_protocol::protocol::Status::Deciding { decision } =
                                    update.view.status
                            {
                                purpose = Some(decision.prompt.purpose);
                            }
                        }
                        "value" if is_click_response == Some(true) => {
                            if let Ok(RawClickReply::Open { prompt }) = map.next_value() {
                                purpose = find_purpose(&prompt.purpose);
                            }
                        }
                        "value" if is_click_response.is_none() => {
                            // Fallback if `value` ever appeared before `command`.
                            let value: serde_json::Value = map.next_value()?;
                            if let Ok(vellum_protocol::prompt::ClickReply::Open { prompt }) =
                                vellum_protocol::prompt::ClickReply::deserialize(value)
                            {
                                purpose = Some(prompt.purpose);
                            }
                        }
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(RawMessage(
                    if is_game_update == Some(true) || is_click_response == Some(true) {
                        purpose
                    } else {
                        None
                    },
                ))
            }
        }
        deserializer.deserialize_map(MapVisitor)
    }
}

/// The number of seats in a list of messages' first `game-update` view, if it has one.
struct FirstSeats(Option<usize>);

impl<'de> Deserialize<'de> for FirstSeats {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SeqVisitor;
        impl<'de> Visitor<'de> for SeqVisitor {
            type Value = FirstSeats;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a sequence of fixture messages")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut seats = None;
                while seats.is_none() {
                    match seq.next_element::<SeatsMessage>()? {
                        Some(message) => seats = message.0,
                        None => return Ok(FirstSeats(None)),
                    }
                }
                // The rest is skipped unread, which a sequence must be to its end.
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(FirstSeats(seats))
            }
        }
        deserializer.deserialize_seq(SeqVisitor)
    }
}

/// The seats in one message's view: None for a message other than a `game-update` event.
struct SeatsMessage(Option<usize>);

/// A view's players, written as `you` and `opponent` for a game of two and as `seats` for
/// more (`vellum_protocol::protocol::Players`).
#[derive(Deserialize)]
struct SeatsUpdate {
    view: SeatsView,
}

#[derive(Deserialize)]
struct SeatsView {
    players: SeatsPlayers,
}

#[derive(Deserialize)]
struct SeatsPlayers {
    #[serde(default)]
    seats: Option<Vec<IgnoredAny>>,
}

impl<'de> Deserialize<'de> for SeatsMessage {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct MapVisitor;
        impl<'de> Visitor<'de> for MapVisitor {
            type Value = SeatsMessage;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a fixture message")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut is_game_update = false;
                let mut seats = None;
                while let Some(key) = map.next_key::<&str>()? {
                    match key {
                        "event" => is_game_update = map.next_value::<&str>()? == ipc::GAME_UPDATE,
                        // The recorder writes `event` before `payload`.
                        "payload" if is_game_update => {
                            let update: SeatsUpdate = map.next_value()?;
                            seats = Some(update.view.players.seats.map_or(2, |seats| seats.len()));
                        }
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(SeatsMessage(seats.filter(|_| is_game_update)))
            }
        }
        deserializer.deserialize_map(MapVisitor)
    }
}

fn parse_prompt_purposes(json: &[u8]) -> Result<Vec<Purpose>, serde_json::Error> {
    Ok(serde_json::from_slice::<MessageList>(json)?.0)
}

#[doc(hidden)]
pub mod internal_tests {
    use super::{Arc, FixtureMessage, MAX_CACHED, ParsedCache};

    pub fn parsed_cache_evicts_least_recently_used_entry() {
        let mut cache = ParsedCache::default();
        let empty: Arc<[FixtureMessage]> = Arc::from([]);
        for i in 0..MAX_CACHED {
            cache.insert(i, Arc::clone(&empty));
        }
        assert_eq!(cache.entries.len(), MAX_CACHED);
        // Touch entry 0 so entry 1 becomes the least recently used.
        assert!(cache.get(0).is_some());
        cache.insert(MAX_CACHED, Arc::clone(&empty));
        assert_eq!(cache.entries.len(), MAX_CACHED);
        assert!(cache.entries.contains_key(&0));
        assert!(!cache.entries.contains_key(&1));
        assert!(cache.entries.contains_key(&MAX_CACHED));
    }
}
