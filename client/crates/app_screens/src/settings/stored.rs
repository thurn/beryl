//! The player's settings as the host saves them: everything on the settings sheet, the stops,
//! the table's key bindings, the keys and buttons bound to actions, and a few values the app keeps without showing them.

use beryl_protocol::StopsSetting;
use game_manual::manual::bindings::Bindings;
use kit_scene::rebinds::Overrides;

use super::{
    FontScale, FpsLimit, Graphics, Locale, ReduceMotion, RenderScale, ScreenSettings, Setting,
    WindowMode, WindowSize,
};

/// Everything the player sets that outlives a game: the web interface's sound settings, its
/// stops and its table key bindings, the settings sheet's other controls, and a few values
/// the app keeps without showing them.
#[allow(clippy::struct_excessive_bools)] // Each is one independent switch the player sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The level every sound is scaled by, from 0 to 100.
    pub master: u8,
    /// The music's level, from 0 to 100.
    pub music: u8,
    /// The sound effects' level, from 0 to 100.
    pub effects: u8,
    /// Whether every sound is off, whatever its level.
    pub muted: bool,
    /// Whether every sound is off while the app's window is not in front.
    pub mute_in_background: bool,
    /// Whether the player gets priority wherever they receive it, even where passing is all
    /// they can do.
    pub full_control: bool,
    /// Where the player stops with the stack empty, and the three automatic choices (Auto Tap,
    /// trigger order and replacement effects), which the session makes.
    pub stops: StopsSetting,
    /// The keys the player bound to the manual table's commands.
    pub bindings: Bindings,
    /// The keys and controller buttons the player bound to the actions of
    /// `data/client/input.json`, by action id and device.
    pub input: Overrides,
    /// The language of the app's text, or `None` until the player picks one (so the host's
    /// system language chooses the default).
    pub locale: Option<Locale>,
    /// Whether a crash report is sent when the app crashes.
    pub collect_crash_reports: bool,
    /// Whether the log of each game is sent when it ends.
    pub collect_gameplay_logs: bool,
    /// Whether the player has answered the prompt that asks whether crash reports and gameplay
    /// logs may be sent. Not shown on the settings sheet.
    pub analytics_answered: bool,
    /// How the visual tier is chosen (the sheet's Quality Level).
    pub graphics: Graphics,
    /// The most frames drawn each second.
    pub fps_limit: FpsLimit,
    /// Whether the app fills the screen or is a window.
    pub window_mode: WindowMode,
    /// The share of the display's pixels drawn in full screen. Kept apart from `window_size`
    /// so that changing `window_mode` loses neither.
    pub render_scale: RenderScale,
    /// The window's size when windowed.
    pub window_size: WindowSize,
    /// How much larger than the default text is drawn.
    pub font_scale: FontScale,
    /// Whether motion is cut down to what shows a change.
    pub reduce_motion: ReduceMotion,
    /// Whether colours on the table carry a mark that does not rely on telling colours apart.
    pub colourblind: bool,
    /// Whether to show and run the frame rate monitor.
    pub fps_monitor: bool,
    /// The AI effort the player chose on the start screen, or `None` until they move its
    /// slider. Not shown on the settings sheet.
    pub effort: Option<u8>,
    /// The AI effort that calibration measured this machine can play at, or `None` before it
    /// has run. Not shown on the settings sheet.
    pub calibrated_effort: Option<u8>,
    /// The brand string of the processor `calibrated_effort` was measured on.
    pub calibrated_brand: Option<String>,
    /// The number of processor cores `calibrated_effort` was measured with.
    pub calibrated_cores: Option<u32>,
}

impl Default for Settings {
    /// The web interface's defaults: music at 35, effects at 70, sound on, the smart stops
    /// with every automatic choice on, every table command on its own keys, and the tier
    /// chosen automatically. Nothing is sent home until the player answers the prompt that
    /// asks.
    fn default() -> Self {
        Self {
            master: 100,
            music: 35,
            effects: 70,
            muted: false,
            mute_in_background: true,
            full_control: false,
            stops: StopsSetting::SMART,
            bindings: Bindings::new(),
            input: Overrides::default(),
            locale: None,
            collect_crash_reports: false,
            collect_gameplay_logs: false,
            analytics_answered: false,
            graphics: Graphics::Automatic,
            fps_limit: FpsLimit::default(),
            window_mode: WindowMode::default(),
            render_scale: RenderScale::default(),
            window_size: WindowSize::default(),
            font_scale: FontScale::default(),
            reduce_motion: ReduceMotion::default(),
            colourblind: false,
            fps_monitor: false,
            effort: None,
            calibrated_effort: None,
            calibrated_brand: None,
            calibrated_cores: None,
        }
    }
}

impl Settings {
    /// The controls shown on the settings sheet.
    #[must_use]
    pub fn screen(&self) -> ScreenSettings {
        ScreenSettings {
            master: self.master,
            music: self.music,
            effects: self.effects,
            muted: self.muted,
            mute_in_background: self.mute_in_background,
            full_control: self.full_control,
            auto_tap: self.stops.auto_tap,
            auto_order: self.stops.auto_order,
            auto_replacement: self.stops.auto_replacement,
            locale: self.locale.unwrap_or_default(),
            collect_crash_reports: self.collect_crash_reports,
            collect_gameplay_logs: self.collect_gameplay_logs,
            graphics: self.graphics,
            fps_limit: self.fps_limit,
            window_mode: self.window_mode,
            render_scale: self.render_scale,
            window_size: self.window_size,
            font_scale: self.font_scale,
            reduce_motion: self.reduce_motion,
            colourblind: self.colourblind,
            fps_monitor: self.fps_monitor,
        }
    }

    /// Makes the change `setting` says. A level over 100 is taken as 100, and moving a level
    /// turns the sound back on, as the web interface's sound panel does.
    pub fn apply(&mut self, setting: Setting) {
        match setting {
            Setting::Master(level) => {
                self.master = level.min(100);
                self.muted = false;
            }
            Setting::Music(level) => {
                self.music = level.min(100);
                self.muted = false;
            }
            Setting::Effects(level) => {
                self.effects = level.min(100);
                self.muted = false;
            }
            Setting::Muted(muted) => self.muted = muted,
            Setting::MuteInBackground(on) => self.mute_in_background = on,
            Setting::FullControl(on) => {
                self.full_control = on;
                self.stops.full_control = on;
            }
            Setting::AutoTap(on) => self.stops.auto_tap = on,
            Setting::AutoOrder(on) => self.stops.auto_order = on,
            Setting::AutoReplacement(on) => self.stops.auto_replacement = on,
            Setting::Locale(locale) => self.locale = Some(locale),
            Setting::CollectCrashReports(on) => self.collect_crash_reports = on,
            Setting::CollectGameplayLogs(on) => self.collect_gameplay_logs = on,
            Setting::Graphics(graphics) => self.graphics = graphics,
            Setting::FpsLimit(limit) => self.fps_limit = limit,
            Setting::WindowMode(mode) => self.window_mode = mode,
            Setting::RenderScale(scale) => self.render_scale = scale,
            Setting::WindowSize(size) => self.window_size = size,
            Setting::FontScale(scale) => self.font_scale = scale,
            Setting::ReduceMotion(reduce) => self.reduce_motion = reduce,
            Setting::Colourblind(on) => self.colourblind = on,
            Setting::FpsMonitor(enabled) => self.fps_monitor = enabled,
        }
    }
}
