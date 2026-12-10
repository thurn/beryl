//! Host rendering preferences and the frame rate readout over the current screen.

use app_screens::performance::MonitorView;
use app_screens::screens::{
    Screen,
    settings::{GEAR_INSET, Message as SettingsMessage},
};
use glam::Vec2;
use kit_base::data::profiles::SlotName;
use kit_base::geometry::Window;
use kit_base::tokens::{size, space};
use kit_frame::frame::Wake;
use kit_scene::SizeClass;
use kit_ui::element::{Action, floats};
use kit_ui::layout::FloatLook;

use super::Client;
use crate::FrameRates;
use crate::settings::{FpsLimit, Graphics, RenderScale};

impl Client {
    /// The desktop window mode and the size to restore when windowed.
    #[must_use]
    pub fn window_setting(&self) -> (crate::settings::WindowMode, (u32, u32)) {
        (self.settings.window_mode, self.settings.window_size.size())
    }

    /// The graphics preference the player selected.
    #[must_use]
    pub fn graphics_setting(&self) -> Graphics {
        self.settings.graphics
    }

    /// The most frames a second the player allows (FPS Limit).
    #[must_use]
    pub fn fps_limit_setting(&self) -> FpsLimit {
        self.settings.fps_limit
    }

    /// The render scale the player selected for full screen.
    #[must_use]
    pub fn render_scale_setting(&self) -> RenderScale {
        self.settings.render_scale
    }

    /// Lets the settings sheet show whether the host's renderer can draw Enhanced.
    pub fn set_enhanced_available(&mut self, available: bool) {
        self.dispatch(&Action::new(SettingsMessage::EnhancedAvailable(available)));
    }

    /// Lets the settings sheet show the commit the app was built from, which only the host's
    /// build knows.
    pub fn set_build_commit(&mut self, commit: &'static str) {
        self.dispatch(&Action::new(SettingsMessage::Build(commit)));
    }

    /// Draws state colours from the colourblind palette while the player has Colourblind
    /// indicators on, and from the default one otherwise.
    pub(super) fn apply_colourblind_setting(&mut self) {
        self.frame.set_colourblind(self.settings.colourblind);
        self.wake = Wake::Now;
    }

    /// Whether the host should measure frame delivery.
    #[must_use]
    pub fn fps_monitor_enabled(&self) -> bool {
        self.settings.fps_monitor
    }

    /// Shows a new sample from the host. Updating the labels can lay out text, so the
    /// host calls this before preparing the frame and only when the displayed values change.
    pub fn set_frame_rates(&mut self, rates: FrameRates) {
        if self.fps_monitor_enabled() && self.features.update_fps_monitor(rates) {
            self.refresh_frame_rates();
            self.wake = Wake::Now;
        }
    }

    /// Leaves room above the opponent's strip in compact windows, where the same corner
    /// already holds the opponent's piles and HUD.
    pub(super) fn layout_window(&self) -> Window {
        let mut window = self.window;
        if self.fps_monitor_enabled() && window.size_class == Some(SizeClass::Compact) {
            window.safe_area.top += size::FPS_MONITOR_BAND;
        }
        window.safe_area.top += self.failure_band();
        window.safe_area.bottom += self.update_band();
        window
    }

    pub(super) fn apply_frame_monitor_setting(&mut self) {
        if !self.fps_monitor_enabled() {
            self.features.update_fps_monitor(FrameRates::default());
            self.layer.float(floats::FRAME_RATES, None);
        }
        if self.window.size_class == Some(SizeClass::Compact) {
            self.resize(self.window);
        } else {
            self.refresh_frame_rates();
        }
    }

    pub(super) fn refresh_frame_rates(&mut self) {
        if !self.fps_monitor_enabled() {
            return;
        }
        let compact = self.window.size_class == Some(SizeClass::Compact);
        let monitor = self.features.fps_monitor_view(
            MonitorView {
                compact,
                tier: self.tier,
            },
            &self.words,
        );
        self.layer.float(floats::FRAME_RATES, Some(monitor));
        self.place_frame_rates(compact);
    }

    fn place_frame_rates(&mut self, compact: bool) {
        let safe = self.window.safe_area;
        let top = if compact { space::S } else { GEAR_INSET };
        let mut point = Vec2::new(safe.left + GEAR_INSET, safe.top + top);
        if matches!(self.features.screen, Screen::Game | Screen::Table)
            && let Some(log) = self.show.table().profile().slot(SlotName::LogToggle)
        {
            // Keep the log control visible in the same corner.
            point.x = point.x.max(log.rect.x + size::ICON_BUTTON + space::M);
            point.y = point.y.max(log.rect.y);
        }
        self.layer.set_float_look(
            floats::FRAME_RATES,
            FloatLook {
                point,
                ..FloatLook::default()
            },
        );
    }
}
