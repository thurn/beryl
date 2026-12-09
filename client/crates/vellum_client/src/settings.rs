//! The player's settings on disk (docs/vellum-3d.md, "Sound" and "Choosing a tier"): `settings.json` in the app's
//! data folder. The app reads it at startup and hands it to the client as `Input::Settings`,
//! and writes it again for each `Request::SaveSettings`, on a thread of its own so that the
//! frame thread does no file I/O. Dropping the `Saver` waits until that thread has written the
//! last settings it was given.

use std::collections::BTreeMap;
use std::fs::{self, File, TryLockError};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};

use vellum_host::Handle;

use app_client::settings::{
    FontScale, FpsLimit, Graphics, Locale, Overrides, ReduceMotion, RenderScale, Settings,
    WindowMode, WindowSize,
};
use game_manual::manual::bindings::Bindings;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use vellum_session::protocol::StopsSetting;

/// The file's name in the data folder.
pub const FILE: &str = "settings.json";

/// The copy of the last primary file that read.
pub const BACKUP: &str = "settings.json.bak";

/// Where `load` sets aside the first file that does not read. Later copies get numbered suffixes.
pub const UNREADABLE: &str = "settings.json.unreadable";

/// The version of the settings file's shape, written in the file as `"version"`. A file with
/// none is version 1, from before the file held one. A new field with a default does not raise
/// it: a field the file lacks takes its default. It is raised only by a change that would make
/// an older library misread a newer file, such as a field that changes its shape or meaning,
/// and that change adds a step to `migrate`. The updater reads it to tell whether two versions
/// may share the file.
pub const VERSION: u32 = 3;

/// The lock file that `save` creates beside the settings and leaves in place. It holds no
/// settings, so a copy of the data folder leaves it out.
pub const LOCK: &str = "settings.json.lock";

/// The settings a newer build may need to read back, including its version and the fields
/// this build does not know at the top level and inside the stops and input objects.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unknown {
    version: Option<u64>,
    fields: Map<String, Value>,
    stops: Map<String, Value>,
    input: Map<String, Value>,
}

impl Unknown {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

/// The file's contents: `Settings`, field for field. A field the file lacks takes the web
/// interface's default, so that a file from an older build still reads. A setting with one of
/// a few values is written by its name (`Named`), such as `"graphics": "automatic"`.
#[allow(clippy::struct_excessive_bools)] // Each is one independent switch the player sets.
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// The file's shape (`VERSION`).
    version: u64,
    master: u8,
    music: u8,
    effects: u8,
    muted: bool,
    mute_in_background: bool,
    full_control: bool,
    /// The stops and the three automatic choices, in the wire's camel case.
    stops: SavedStops,
    /// The keys and controller buttons the player bound to actions (`Settings::input`).
    input: SavedInput,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "named_option"
    )]
    locale: Option<Locale>,
    collect_crash_reports: bool,
    collect_gameplay_logs: bool,
    analytics_answered: bool,
    /// The sheet's Quality Level.
    #[serde(with = "named")]
    graphics: Graphics,
    #[serde(with = "named")]
    fps_limit: FpsLimit,
    #[serde(with = "named")]
    window_mode: WindowMode,
    #[serde(with = "named")]
    render_scale: RenderScale,
    /// Such as `"1280x720"`.
    #[serde(with = "named")]
    window_size: WindowSize,
    #[serde(with = "named")]
    font_scale: FontScale,
    #[serde(with = "named")]
    reduce_motion: ReduceMotion,
    colourblind: bool,
    fps_monitor: bool,
    effort: Option<u8>,
    calibrated_effort: Option<u8>,
    calibrated_brand: Option<String>,
    calibrated_cores: Option<u32>,
    /// Every field this build does not know (`Unknown`).
    #[serde(flatten)]
    unknown: Map<String, Value>,
}

/// The wire's stops and any fields a later build added to the file beside them.
#[derive(Default, Serialize, Deserialize)]
struct SavedStops {
    #[serde(flatten)]
    settings: StopsSetting,
    #[serde(flatten)]
    unknown: Map<String, Value>,
}

/// `Overrides`, by device: each action id's binding, or `null` for an action that lost its key
/// or button to another. A file from before actions could be rebound has none, and every action
/// keeps its defaults.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedInput {
    keyboard: BTreeMap<String, Option<String>>,
    controller: BTreeMap<String, Option<String>>,
    #[serde(flatten)]
    unknown: Map<String, Value>,
}

/// Writes and reads a `Named` value as its name.
mod named {
    use app_client::settings::Named;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<T: Named + Copy, S: Serializer>(
        value: &T,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&value.name())
    }

    pub fn deserialize<'de, T: Named, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<T, D::Error> {
        let name = String::deserialize(deserializer)?;
        T::from_name(&name).ok_or_else(|| D::Error::custom(format!("unknown value {name:?}")))
    }
}

/// Writes and reads an optional `Named` value as its name when present.
mod named_option {
    use app_client::settings::Named;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    #[expect(
        clippy::ref_option,
        reason = "serde's `with` serialize signature passes `&Option<T>`"
    )]
    pub fn serialize<T: Named + Copy, S: Serializer>(
        value: &Option<T>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(value) => serializer.serialize_str(&value.name()),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, T: Named, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<T>, D::Error> {
        let Some(name) = Option::<String>::deserialize(deserializer)? else {
            return Ok(None);
        };
        T::from_name(&name)
            .map(Some)
            .ok_or_else(|| D::Error::custom(format!("unknown value {name:?}")))
    }
}

impl Default for Saved {
    fn default() -> Self {
        Settings::default().into()
    }
}

impl From<Settings> for Saved {
    fn from(settings: Settings) -> Self {
        Self {
            version: VERSION.into(),
            master: settings.master,
            music: settings.music,
            effects: settings.effects,
            muted: settings.muted,
            mute_in_background: settings.mute_in_background,
            full_control: settings.full_control,
            stops: SavedStops {
                settings: settings.stops,
                unknown: Map::new(),
            },
            input: SavedInput {
                keyboard: settings.input.keyboard,
                controller: settings.input.controller,
                unknown: Map::new(),
            },
            locale: settings.locale,
            collect_crash_reports: settings.collect_crash_reports,
            collect_gameplay_logs: settings.collect_gameplay_logs,
            analytics_answered: settings.analytics_answered,
            graphics: settings.graphics,
            fps_limit: settings.fps_limit,
            window_mode: settings.window_mode,
            render_scale: settings.render_scale,
            window_size: settings.window_size,
            font_scale: settings.font_scale,
            reduce_motion: settings.reduce_motion,
            colourblind: settings.colourblind,
            fps_monitor: settings.fps_monitor,
            effort: settings.effort,
            calibrated_effort: settings.calibrated_effort,
            calibrated_brand: settings.calibrated_brand,
            calibrated_cores: settings.calibrated_cores,
            unknown: Map::new(),
        }
    }
}

impl From<Saved> for Settings {
    fn from(saved: Saved) -> Self {
        Self {
            master: saved.master.min(100),
            music: saved.music.min(100),
            effects: saved.effects.min(100),
            muted: saved.muted,
            mute_in_background: saved.mute_in_background,
            full_control: saved.full_control,
            stops: saved.stops.settings,
            input: Overrides {
                keyboard: saved.input.keyboard,
                controller: saved.input.controller,
            },
            locale: saved.locale,
            collect_crash_reports: saved.collect_crash_reports,
            collect_gameplay_logs: saved.collect_gameplay_logs,
            analytics_answered: saved.analytics_answered,
            graphics: saved.graphics,
            fps_limit: saved.fps_limit,
            window_mode: saved.window_mode,
            render_scale: saved.render_scale,
            window_size: saved.window_size,
            font_scale: saved.font_scale,
            reduce_motion: saved.reduce_motion,
            colourblind: saved.colourblind,
            fps_monitor: saved.fps_monitor,
            effort: saved.effort,
            calibrated_effort: saved.calibrated_effort,
            calibrated_brand: saved.calibrated_brand,
            calibrated_cores: saved.calibrated_cores,
        }
    }
}

/// Upgrades the contents of a settings file to the current shape. A file with no
/// `"version"` is version 1. Manual shortcuts in the old `bindings` field move into
/// `input.keyboard`, wherever the old field appears. The version of a later file is kept.
///
/// # Errors
///
/// When the file or its legacy bindings do not have the expected shape.
pub fn migrate(mut value: Value) -> Result<Value, String> {
    let Some(object) = value.as_object_mut() else {
        return Err("the file is not an object".to_owned());
    };
    let version = match object.get("version") {
        None => 1,
        Some(version) => version
            .as_u64()
            .ok_or_else(|| format!("the version {version} is not a number"))?,
    };
    if let Some(bindings) = object.remove("bindings") {
        migrate_bindings(object, bindings)?;
    }
    if version < u64::from(VERSION) {
        object.insert("version".to_owned(), Value::from(VERSION));
    }
    Ok(value)
}

/// Moves the legacy shortcuts into the keyboard map while keeping the rest of `input`.
fn migrate_bindings(object: &mut Map<String, Value>, bindings: Value) -> Result<(), String> {
    let bindings = serde_json::from_value(bindings).map_err(|error| error.to_string())?;
    let input = object
        .entry("input")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| "input is not an object".to_owned())?;
    let keyboard = input
        .entry("keyboard")
        .or_insert_with(|| Value::Object(Map::new()));
    let mut overrides = Overrides {
        keyboard: serde_json::from_value(std::mem::take(keyboard))
            .map_err(|error| error.to_string())?,
        controller: BTreeMap::new(),
    };
    Bindings::migrate_legacy(&mut overrides, bindings);
    *keyboard = serde_json::to_value(overrides.keyboard).map_err(|error| error.to_string())?;
    Ok(())
}

/// What `load` found in the data folder.
#[derive(Debug, Default, PartialEq)]
pub struct Loaded {
    /// The saved settings; `None` when there are none to read, and the defaults apply.
    pub settings: Option<Settings>,
    /// The fields of the file that this build does not know, for the writer to keep.
    pub unknown: Unknown,
    /// Why `settings.json` could not be read, when it could not. `settings` then holds the
    /// backup's settings, or `None` when the backup could not be read either.
    pub problem: Option<String>,
}

/// Reads the settings and the fields this build does not know from the same bytes.
fn parse(bytes: &[u8]) -> Result<(Settings, Unknown), String> {
    let value: Value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let mut saved = Saved::deserialize(migrate(value)?).map_err(|error| error.to_string())?;
    let unknown = Unknown {
        version: (saved.version > u64::from(VERSION)).then_some(saved.version),
        fields: std::mem::take(&mut saved.unknown),
        stops: std::mem::take(&mut saved.stops.unknown),
        input: std::mem::take(&mut saved.input.unknown),
    };
    Ok((saved.into(), unknown))
}

/// Reads the settings, falling back on the backup when the primary file is missing or
/// unreadable. If the folder can be locked, it also refreshes the backup from a readable
/// primary file or sets aside an unreadable one.
#[must_use]
pub fn load(dir: &Path) -> Loaded {
    let lock = lock(dir).ok();
    load_in(dir, lock.is_some()).0
}

/// Returns a write error if the primary could neither be read nor safely set aside.
fn load_in(dir: &Path, writable: bool) -> (Loaded, Result<(), String>) {
    let path = dir.join(FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return (fallback(dir, None), Ok(()));
        }
        Err(error) => {
            let problem = format!("{}: {error}", path.display());
            return (fallback(dir, Some(problem.clone())), Err(problem));
        }
    };
    match parse(&bytes) {
        Ok((settings, unknown)) => {
            if writable && let Err(error) = write_synced(dir, BACKUP, &bytes) {
                eprintln!("vellum: the settings could not be backed up: {error}");
            }
            (
                Loaded {
                    settings: Some(settings),
                    unknown,
                    problem: None,
                },
                Ok(()),
            )
        }
        Err(error) => {
            let mut problem = format!("{}: {error}", path.display());
            let recovery = if writable {
                set_aside(dir, &path)
                    .map_err(|error| format!("{problem}; it could not be set aside: {error}"))
            } else {
                Ok(())
            };
            if let Err(error) = &recovery {
                problem.clone_from(error);
            }
            (fallback(dir, Some(problem)), recovery)
        }
    }
}

fn fallback(dir: &Path, problem: Option<String>) -> Loaded {
    let path = dir.join(BACKUP);
    let backup = match fs::read(&path) {
        Ok(bytes) => parse(&bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Loaded {
                problem,
                ..Loaded::default()
            };
        }
        Err(error) => Err(error.to_string()),
    };
    match backup {
        Ok((settings, unknown)) => Loaded {
            settings: Some(settings),
            unknown,
            problem,
        },
        Err(error) => {
            let backup = format!("{}: {error}", path.display());
            let problem = Some(match problem {
                Some(primary) => format!("{primary}; {backup}"),
                None => backup,
            });
            Loaded {
                problem,
                ..Loaded::default()
            }
        }
    }
}

/// The folder is locked before choosing a name, so two clients cannot choose the same one.
fn set_aside(dir: &Path, path: &Path) -> io::Result<()> {
    let mut unreadable = dir.join(UNREADABLE);
    let mut suffix = 0_u64;
    loop {
        match fs::symlink_metadata(&unreadable) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return fs::rename(path, unreadable);
            }
            Err(error) => return Err(error),
            Ok(_) => {
                suffix += 1;
                unreadable = dir.join(format!("{UNREADABLE}.{suffix}"));
            }
        }
    }
}

/// Holds the same operating-system lock for every desktop and phone writer. The lock file
/// keeps its name across saves and is left in place when the handle closes.
fn lock(dir: &Path) -> Result<File, String> {
    let path = dir.join(LOCK);
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(format!(
            "{}: another client has the settings open",
            path.display()
        )),
        Err(TryLockError::Error(error)) => Err(format!("{}: {error}", path.display())),
    }
}

/// Writes `settings` and the fields of the file that this build does not know to the data
/// folder, making the folder if it is missing.
///
/// # Errors
///
/// When the folder cannot be locked or the file cannot be written.
pub fn save(dir: &Path, settings: Settings, unknown: &Unknown) -> Result<(), String> {
    let _lock = lock_for_save(dir)?;
    save_locked(dir, settings, unknown)
}

fn lock_for_save(dir: &Path) -> Result<File, String> {
    fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    lock(dir)
}

fn save_locked(dir: &Path, settings: Settings, unknown: &Unknown) -> Result<(), String> {
    let mut saved = Saved::from(settings);
    if let Some(version) = unknown.version {
        saved.version = version;
    }
    saved.unknown.clone_from(&unknown.fields);
    saved.stops.unknown.clone_from(&unknown.stops);
    saved.input.unknown.clone_from(&unknown.input);
    let result = serde_json::to_vec_pretty(&saved)
        .map_err(io::Error::other)
        .and_then(|bytes| write_synced(dir, FILE, &bytes));
    result.map_err(|error| format!("{}: {error}", dir.join(FILE).display()))
}

/// Writes `bytes` beside their final name and syncs them before replacing the file. The primary
/// and backup each have a temporary file of their own, so an interrupted write leaves the
/// previous file in place.
fn write_synced(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let partial = dir.join(format!("{name}.partial"));
    let mut file = File::create(&partial)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&partial, dir.join(name))?;
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(())
}

/// Writes settings on a thread of its own. A burst of changes, such as a slider dragged, is
/// written once, as its last settings. Dropping it closes the thread's queue and waits for the
/// thread to write the last settings it was sent, so that a new version of the library loaded
/// right after a change reads it.
pub struct Saver {
    /// `None` only while the saver drops.
    sender: Option<Sender<Settings>>,
    thread: Option<Handle<()>>,
}

impl Saver {
    /// Loads the player's settings and starts their writer under the same lock. The writer keeps
    /// the lock until it has flushed its last change. If the lock or recovery fails, the settings
    /// are still loaded where possible, and attempts to save report the error to `failed`.
    #[must_use]
    pub fn open(dir: PathBuf, failed: impl Fn(&str) + Send + 'static) -> (Loaded, Self) {
        let lock = lock_for_save(&dir);
        let (loaded, recovery) = load_in(&dir, lock.is_ok());
        let lock = lock.and_then(|file| recovery.map(|()| file));
        let unknown = loaded.unknown.clone();
        let (sender, receiver) = mpsc::channel::<Settings>();
        let thread = vellum_host::spawn_named("settings writer", move || {
            while let Ok(mut settings) = receiver.recv() {
                // Only the latest of the settings already waiting is worth writing.
                while let Ok(later) = receiver.try_recv() {
                    settings = later;
                }
                match &lock {
                    Ok(_) => {
                        if let Err(error) = save_locked(&dir, settings, &unknown) {
                            failed(&error);
                        }
                    }
                    Err(error) => failed(error),
                }
            }
        });
        (
            loaded,
            Self {
                sender: Some(sender),
                thread: Some(thread),
            },
        )
    }

    /// Asks the thread to write `settings`.
    pub fn save(&self, settings: Settings) {
        if let Some(sender) = &self.sender {
            // The thread ends only when the saver drops, or after a panic, which it logged.
            let _ = sender.send(settings);
        }
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.sender = None;
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            eprintln!("vellum: the settings writer panicked");
        }
    }
}
