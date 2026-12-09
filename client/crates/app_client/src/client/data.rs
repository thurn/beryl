//! Applies tuning from the host and shows a notice when an edit cannot be loaded.

use std::sync::Arc;

use glam::Vec2;
use vellum_messages::Msg;

use super::Client;
use app_screens::screens;
use kit_base::data::Data;
use kit_base::tokens::{color, size, type_style};
use kit_frame::frame::Wake;
use kit_text::text::FontError;
use kit_ui::element::{floats, row, text};
use kit_ui::layout::FloatLook;

impl Client {
    /// Registers a script font file at run time, clears cached text shaping, and lays out
    /// visible text and badges again so they use the new fallback chain.
    ///
    /// # Errors
    ///
    /// Returns [`FontError`] if `bytes` holds no font or all 255 font file indices are in use.
    pub fn register_font(&mut self, bytes: Vec<u8>) -> Result<u8, FontError> {
        self.register_font_bytes(Arc::new(bytes))
    }

    /// Like [`Client::register_font`], sharing an existing allocation of the font file's bytes.
    ///
    /// # Errors
    ///
    /// Returns [`FontError`] if `bytes` holds no font or all 255 font file indices are in use.
    pub fn register_font_bytes(&mut self, bytes: Arc<Vec<u8>>) -> Result<u8, FontError> {
        let index = self.layer.register_font_bytes(bytes)?;
        if self.show.badges_mut().shaped() {
            let (text, glyphs) = self.layer.text_and_glyphs();
            self.show.shape_badges(text, glyphs, self.window.scale);
        }
        self.wake = Wake::Now;
        Ok(index)
    }
    pub(super) fn set_data(&mut self, data: Arc<Data>) {
        self.layer.float(floats::DATA_ERROR, None);
        if self.data() != &data {
            self.layer.set_tuning(data.flat);
            self.show.set_data(data);
            self.restart_story();
            self.resize(self.window);
            // Badge sizes are part of shaping: shaped badges are shaped again at the new sizes
            // now, so that no frame draws text shaped at the old ones.
            if self.show.badges_mut().shaped() {
                let (text, glyphs) = self.layer.text_and_glyphs();
                self.show.shape_badges(text, glyphs, self.window.scale);
            }
        }
    }

    /// Shows a notice over the current screen until valid tuning arrives.
    pub(super) fn show_data_error(&mut self) {
        let mut notice = row()
            .background(color::TIMING_REFUSAL)
            .border((color::STAT_DOWN, 1.0))
            .radius(size::TIMING_REFUSAL_RADIUS)
            .passes(true)
            .child(
                text(
                    &self
                        .words
                        .format(&Msg::screens_remaining_data_reload_failed()),
                )
                .style(type_style::TIMING_REFUSAL),
            );
        let (across, down) = (
            size::TIMING_REFUSAL_PADDING_X,
            size::TIMING_REFUSAL_PADDING_Y,
        );
        notice.style.padding = [down, across, down, across];
        self.layer.float(floats::DATA_ERROR, Some(notice));
        self.place_data_error();
    }

    pub(super) fn place_data_error(&mut self) {
        self.layer.set_float_look(
            floats::DATA_ERROR,
            FloatLook {
                point: Vec2::new(
                    self.window.size.width * 0.5,
                    self.layout_window().safe_area.top + screens::GEAR_INSET,
                ),
                anchor: Vec2::new(0.5, 0.0),
                ..FloatLook::default()
            },
        );
    }
}
