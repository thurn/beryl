//! The settings sheet's controls and the changes a player can make from it.

mod choices;
mod stored;

pub use choices::{
    FontScale, FpsLimit, Graphics, Locale, Named, ReduceMotion, RenderScale, WindowMode, WindowSize,
};
pub use kit_scene::rebinds::Overrides;
pub use stored::Settings;

/// The values displayed by the settings sheet.
#[allow(clippy::struct_excessive_bools)] // Each is one independent switch on the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenSettings {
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
    /// Whether the player gets priority wherever they receive it.
    pub full_control: bool,
    /// Whether mana costs are paid from the player's lands without asking which to tap.
    pub auto_tap: bool,
    /// Whether the player's triggered abilities that trigger together are put on the stack
    /// in an order chosen for them.
    pub auto_order: bool,
    /// Whether the replacement effect applied first to an event is chosen for the player.
    pub auto_replacement: bool,
    /// The language of the app's text.
    pub locale: Locale,
    /// Whether a crash report is sent when the app crashes.
    pub collect_crash_reports: bool,
    /// Whether the log of each game is sent when it ends.
    pub collect_gameplay_logs: bool,
    /// How the visual tier is chosen.
    pub graphics: Graphics,
    /// The most frames drawn each second.
    pub fps_limit: FpsLimit,
    /// Whether the app fills the screen or is a window.
    pub window_mode: WindowMode,
    /// The share of the display's pixels drawn in full screen.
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
}

/// One change to the settings, as a control on the settings sheet makes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    /// The level every sound is scaled by, from 0 to 100.
    Master(u8),
    /// The music's level, from 0 to 100.
    Music(u8),
    /// The sound effects' level, from 0 to 100.
    Effects(u8),
    Muted(bool),
    MuteInBackground(bool),
    FullControl(bool),
    AutoTap(bool),
    AutoOrder(bool),
    AutoReplacement(bool),
    Locale(Locale),
    CollectCrashReports(bool),
    CollectGameplayLogs(bool),
    Graphics(Graphics),
    FpsLimit(FpsLimit),
    WindowMode(WindowMode),
    RenderScale(RenderScale),
    WindowSize(WindowSize),
    FontScale(FontScale),
    ReduceMotion(ReduceMotion),
    Colourblind(bool),
    FpsMonitor(bool),
}

impl Setting {
    /// The level a level setting sets, from 0 to 100, or `None` for a switch.
    #[must_use]
    pub fn level(self) -> Option<u8> {
        match self {
            Self::Master(level) | Self::Music(level) | Self::Effects(level) => Some(level),
            Self::Muted(_)
            | Self::MuteInBackground(_)
            | Self::FullControl(_)
            | Self::AutoTap(_)
            | Self::AutoOrder(_)
            | Self::AutoReplacement(_)
            | Self::Locale(_)
            | Self::CollectCrashReports(_)
            | Self::CollectGameplayLogs(_)
            | Self::Graphics(_)
            | Self::FpsLimit(_)
            | Self::WindowMode(_)
            | Self::RenderScale(_)
            | Self::WindowSize(_)
            | Self::FontScale(_)
            | Self::ReduceMotion(_)
            | Self::Colourblind(_)
            | Self::FpsMonitor(_) => None,
        }
    }

    /// The same level setting at `level`, or the switch unchanged.
    #[must_use]
    pub fn at_level(self, level: u8) -> Self {
        match self {
            Self::Master(_) => Self::Master(level),
            Self::Music(_) => Self::Music(level),
            Self::Effects(_) => Self::Effects(level),
            switch @ (Self::Muted(_)
            | Self::MuteInBackground(_)
            | Self::FullControl(_)
            | Self::AutoTap(_)
            | Self::AutoOrder(_)
            | Self::AutoReplacement(_)
            | Self::Locale(_)
            | Self::CollectCrashReports(_)
            | Self::CollectGameplayLogs(_)
            | Self::Graphics(_)
            | Self::FpsLimit(_)
            | Self::WindowMode(_)
            | Self::RenderScale(_)
            | Self::WindowSize(_)
            | Self::FontScale(_)
            | Self::ReduceMotion(_)
            | Self::Colourblind(_)
            | Self::FpsMonitor(_)) => switch,
        }
    }
}
