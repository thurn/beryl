//! The player's settings on disk (docs/beryl-3d.md, "Sound" and "Choosing a tier"): `settings.json` in the app's
//! data folder. The app reads it at startup and hands it to the client as `Input::Settings`,
//! and writes it again for each `Request::SaveSettings`, on a thread of its own so that the
//! frame thread does no file I/O.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};

use app_client::settings::{
    FontScale, FpsLimit, Graphics, Locale, Overrides, ReduceMotion, RenderScale, Settings,
    WindowMode, WindowSize,
};
use beryl_session::protocol::StopsSetting;
use game_manual::manual::bindings::Bindings;
use serde::{Deserialize, Serialize};

/// The file's name in the data folder.
pub const FILE: &str = "settings.json";

/// The version of the settings file's shape. The file holds no version of its own: a field it
/// lacks takes its default. Raised when a change would make an older library misread a newer
/// file, so that the updater can tell whether two versions may share it.
pub const VERSION: u32 = 1;

/// The file's contents: `Settings`, field for field. A field the file lacks takes the web
/// interface's default, so that a file from an older build still reads. A setting with one of
/// a few values is written by its name (`Named`), such as `"graphics": "automatic"`.
#[allow(clippy::struct_excessive_bools)] // Each is one independent switch the player sets.
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Saved {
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
    #[serde(with = "named")]
    locale: Locale,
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

impl Default for Saved {
    fn default() -> Self {
        Settings::default().into()
    }
}

impl From<Settings> for Saved {
    fn from(settings: Settings) -> Self {
        Self {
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

/// Writes `settings` to `settings.json` in `dir`, making the folder if it is missing. The file
/// is written whole beside its final name and then renamed, so that a crash never leaves half
/// of one.
///
/// # Errors
///
/// When the folder or the file cannot be written.
pub fn save(dir: &Path, settings: Settings) -> Result<(), String> {
    let path = dir.join(FILE);
    let text = serde_json::to_string_pretty(&Saved::from(settings))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let partial = dir.join(format!("{FILE}.partial"));
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&partial, text))
        .and_then(|()| std::fs::rename(&partial, &path))
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// The settings `settings.json` in `dir` holds; `None` when there is no such file.
///
/// # Errors
///
/// When the file exists but cannot be read or is not settings.
pub fn load(dir: &Path) -> Result<Option<Settings>, String> {
    let path = dir.join(FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let saved: Saved =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(Some(saved.into()))
}

/// Writes settings on a thread of its own. A burst of changes, such as a slider dragged, is
/// written once, as its last settings.
pub struct Saver {
    sender: Sender<Settings>,
}

impl Saver {
    /// Starts the thread that writes settings into `dir`.
    #[must_use]
    pub fn start(dir: PathBuf) -> Self {
        let (sender, receiver) = mpsc::channel::<Settings>();
        let started = std::thread::Builder::new()
            .name("settings writer".to_owned())
            .spawn(move || {
                while let Ok(mut settings) = receiver.recv() {
                    // Only the latest of the settings already waiting is worth writing.
                    while let Ok(later) = receiver.try_recv() {
                        settings = later;
                    }
                    if let Err(error) = save(&dir, settings) {
                        eprintln!("beryl: the settings could not be saved: {error}");
                    }
                }
            });
        if let Err(error) = started {
            eprintln!("beryl: the settings will not be saved: {error}");
        }
        Self { sender }
    }

    /// Asks the thread to write `settings`.
    pub fn save(&self, settings: Settings) {
        // The thread ends only with the app, or never started, which was logged then.
        let _ = self.sender.send(settings);
    }
}
