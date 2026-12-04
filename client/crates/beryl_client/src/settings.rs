//! The player's settings on disk (docs/beryl-3d.md, "Sound" and "Choosing a tier"): `settings.json` in the app's
//! data folder. The app reads it at startup and hands it to the client as `Input::Settings`,
//! and writes it again for each `Request::SaveSettings`, on a thread of its own so that the
//! frame thread does no file I/O. Dropping the `Saver` waits until that thread has written the
//! last settings it was given.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};

use beryl_host::Handle;

use app_client::settings::{
    FontScale, FpsLimit, Graphics, Locale, Overrides, ReduceMotion, RenderScale, Settings,
    WindowMode, WindowSize,
};
use beryl_session::protocol::StopsSetting;
use game_manual::manual::bindings::Bindings;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The file's name in the data folder.
pub const FILE: &str = "settings.json";

/// The copy of the last file that read, which `load` falls back on when `FILE` does not.
pub const BACKUP: &str = "settings.json.bak";

/// Where `load` sets aside a file that does not read, so that the player's values in it are
/// not overwritten by the next save.
pub const UNREADABLE: &str = "settings.json.unreadable";

/// The version of the settings file's shape, written in the file as `"version"`. A file with
/// none is version 1, from before the file held one. A new field with a default does not raise
/// it: a field the file lacks takes its default. It is raised only by a change that would make
/// an older library misread a newer file, such as a field that changes its shape or meaning,
/// and that change adds a step to `migrate`. The updater reads it to tell whether two versions
/// may share the file.
pub const VERSION: u32 = 2;

/// The fields of a settings file that this build does not know, such as those a newer build
/// wrote. They are written back beside the settings, so that running an older build does not
/// lose a newer build's values.
pub type Unknown = Map<String, Value>;

/// The file's contents: `Settings`, field for field. A field the file lacks takes the web
/// interface's default, so that a file from an older build still reads. A setting with one of
/// a few values is written by its name (`Named`), such as `"graphics": "automatic"`.
#[allow(clippy::struct_excessive_bools)] // Each is one independent switch the player sets.
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// The file's shape (`VERSION`).
    version: u32,
    master: u8,
    music: u8,
    effects: u8,
    muted: bool,
    mute_in_background: bool,
    full_control: bool,
    /// The stops and the three automatic choices, in the wire's camel case.
    stops: StopsSetting,
    /// The table commands whose keys the player changed, by command id (`Bindings`).
    bindings: BTreeMap<String, Option<String>>,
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
    unknown: Unknown,
}

/// `Overrides`, by device: each action id's binding, or `null` for an action that lost its key
/// or button to another. A file from before actions could be rebound has none, and every action
/// keeps its defaults.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedInput {
    keyboard: BTreeMap<String, Option<String>>,
    controller: BTreeMap<String, Option<String>>,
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
            version: VERSION,
            master: settings.master,
            music: settings.music,
            effects: settings.effects,
            muted: settings.muted,
            mute_in_background: settings.mute_in_background,
            full_control: settings.full_control,
            stops: settings.stops,
            bindings: settings.bindings.overrides().clone(),
            input: SavedInput {
                keyboard: settings.input.keyboard,
                controller: settings.input.controller,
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
            unknown: Unknown::new(),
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
            stops: saved.stops,
            bindings: Bindings::from_overrides(saved.bindings),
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

/// Turns the contents of a settings file of any version into the shape of `VERSION`, keeping
/// every value. A file with no `"version"` is version 1. Version 1 differs from version 2 only
/// in lacking the version, so its step only adds it. A file of a later version than this build
/// knows is left as it is: `load` reads the fields it knows and keeps the rest (`Unknown`).
///
/// # Errors
///
/// When `value` is not an object, or its version is not a number.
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
    if version < 2 {
        object.insert("version".to_owned(), Value::from(2));
    }
    Ok(value)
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

/// Reads the settings in `text` and the fields among them that this build does not know.
fn parse(text: &str) -> Result<(Settings, Unknown), String> {
    let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let mut saved = Saved::deserialize(migrate(value)?).map_err(|error| error.to_string())?;
    let unknown = std::mem::take(&mut saved.unknown);
    Ok((saved.into(), unknown))
}

/// The settings `settings.json` in `dir` holds, with the fields it holds that this build does
/// not know. After the file reads, it is copied to `settings.json.bak`. A file that does not
/// read is renamed `settings.json.unreadable`, replacing an older one, and the backup is read
/// in its place; with no backup that reads, the defaults apply. Either way `problem` says why.
#[must_use]
pub fn load(dir: &Path) -> Loaded {
    let path = dir.join(FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Loaded::default(),
        Err(error) => {
            return Loaded {
                problem: Some(format!("{}: {error}", path.display())),
                ..Loaded::default()
            };
        }
    };
    match parse(&text) {
        Ok((settings, unknown)) => {
            if let Err(error) = std::fs::copy(&path, dir.join(BACKUP)) {
                eprintln!("beryl: the settings could not be backed up: {error}");
            }
            Loaded {
                settings: Some(settings),
                unknown,
                problem: None,
            }
        }
        Err(error) => {
            let problem = format!("{}: {error}", path.display());
            let problem = match std::fs::rename(&path, dir.join(UNREADABLE)) {
                Ok(()) => problem,
                Err(error) => format!("{problem}; it could not be set aside: {error}"),
            };
            let backup = std::fs::read_to_string(dir.join(BACKUP))
                .map_err(|error| error.to_string())
                .and_then(|text| parse(&text));
            match backup {
                Ok((settings, unknown)) => Loaded {
                    settings: Some(settings),
                    unknown,
                    problem: Some(problem),
                },
                Err(error) => Loaded {
                    problem: Some(format!(
                        "{problem}; the backup could not be read either: {error}"
                    )),
                    ..Loaded::default()
                },
            }
        }
    }
}

/// Writes `settings`, and the fields of the file that this build does not know (`unknown`), to
/// `settings.json` in `dir`, making the folder if it is missing. The file is written whole
/// beside its final name, synced to the disk, and then renamed over it, so that neither a crash
/// nor a power loss leaves half of one or an empty one.
///
/// # Errors
///
/// When the folder or the file cannot be written.
pub fn save(dir: &Path, settings: Settings, unknown: &Unknown) -> Result<(), String> {
    let path = dir.join(FILE);
    let mut saved = Saved::from(settings);
    // A field this build knows is never taken from `unknown`, which holds none of them anyway.
    saved.unknown.clone_from(unknown);
    let text = serde_json::to_string_pretty(&saved)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    write_synced(dir, &path, text.as_bytes())
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Writes `bytes` to a temporary file in `dir`, syncs it, renames it to `path` and, on unix,
/// syncs the folder so that the rename itself survives a power loss. Windows cannot open a
/// folder as a file, and its rename needs no folder sync.
fn write_synced(dir: &Path, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let partial = dir.join(format!("{FILE}.partial"));
    std::fs::create_dir_all(dir)?;
    let mut file = std::fs::File::create(&partial)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&partial, path)?;
    #[cfg(unix)]
    std::fs::File::open(dir)?.sync_all()?;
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
    /// Starts the thread that writes settings into `dir`, each time with `unknown`, the fields
    /// of the loaded file that this build does not know (`Loaded::unknown`).
    #[must_use]
    ///
    /// `failed` is called with the error's description each time a write fails, from the writer
    /// thread. It is a parameter so that this crate does not depend on the session crate's
    /// journal.
    pub fn start(dir: PathBuf, unknown: Unknown, failed: impl Fn(&str) + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel::<Settings>();
        let thread = beryl_host::spawn_named("settings writer", move || {
            while let Ok(mut settings) = receiver.recv() {
                // Only the latest of the settings already waiting is worth writing.
                while let Ok(later) = receiver.try_recv() {
                    settings = later;
                }
                if let Err(error) = save(&dir, settings, &unknown) {
                    failed(&error);
                }
            }
        });
        Self {
            sender: Some(sender),
            thread: Some(thread),
        }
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
            eprintln!("beryl: the settings writer panicked");
        }
    }
}
