//! Starts the replay driver in a window using the same data as the client.

use std::sync::Arc;

use beryl_protocol::protocol::Side;
use kit_base::data::Data;
use kit_ui::input::{Size, Tier, Window};

use super::{Capture, Client, Config, Cues, DriverError, Page, Recording, Responses, TICK};

impl Page {
    /// The recording at its start, as `seat` sees it in a window of `size` logical points.
    /// The client data selects the profile.
    ///
    /// # Errors
    ///
    /// When a view in the recording cannot be read.
    pub fn new(
        data: Arc<Data>,
        recording: Arc<Recording>,
        seat: Side,
        size: Size,
    ) -> Result<Self, DriverError> {
        Self::in_window(
            data,
            recording,
            seat,
            Window {
                size,
                ..Window::default()
            },
        )
    }

    /// The recording at its start in the given window, using the client's selected profile.
    ///
    /// # Errors
    ///
    /// When a view in the recording cannot be read.
    pub fn in_window(
        data: Arc<Data>,
        recording: Arc<Recording>,
        seat: Side,
        window: Window,
    ) -> Result<Self, DriverError> {
        Self::in_window_with_words(data, recording, seat, window, game_table::words::english())
    }

    /// The recording at its start in the given window, formatting every message with `words`.
    ///
    /// # Errors
    ///
    /// When a view in the recording cannot be read.
    pub fn in_window_with_words(
        data: Arc<Data>,
        recording: Arc<Recording>,
        seat: Side,
        window: Window,
        words: game_table::words::Words,
    ) -> Result<Self, DriverError> {
        Self::in_window_with_words_and_font(data, recording, seat, window, words, None)
    }

    /// The recording at its start with a locale's formatter and optional script font.
    ///
    /// # Errors
    ///
    /// When a view or the script font cannot be read.
    pub fn in_window_with_words_and_font(
        data: Arc<Data>,
        recording: Arc<Recording>,
        seat: Side,
        window: Window,
        words: game_table::words::Words,
        fallback_font: Option<Arc<Vec<u8>>>,
    ) -> Result<Self, DriverError> {
        let views = recording.views().map_err(DriverError)?.into();
        let cards = recording.card_records().map_err(DriverError)?.map(Arc::new);
        let mut page = Self {
            responses: Responses::shared(Arc::clone(&recording)),
            recording,
            views,
            cards,
            name: "recording".to_owned(),
            seat,
            size: window.size,
            scale: window.scale,
            safe_area: window.safe_area,
            tier: Tier::Baseline,
            words,
            tick: TICK,
            cues: Cues::default(),
            client: Client::new(data, Config::LARGEST),
            now: 0,
            #[cfg(feature = "stories")]
            story_moment: None,
            released: 0,
            batch: 0,
            rest_since: None,
            inputs: Vec::new(),
            given_at: Vec::new(),
            capture: Capture::None,
            plants: Vec::new(),
            catch_up: true,
            moments: None,
            steps: None,
            heard: Vec::new(),
            glyphs: Vec::new(),
            fallback_font,
            missing_character: None,
            stories: Arc::default(),
            stub_atlas: true,
        };
        page.begin()
            .map_err(|error| DriverError(error.to_string()))?;
        Ok(page)
    }

    /// The same page at its start, drawn in `tier`: the client leaves out the records that tier
    /// does not draw. Where everything is stays the same.
    #[must_use]
    pub fn with_tier(mut self, tier: Tier) -> Self {
        if tier != self.tier {
            self.tier = tier;
            self.restart();
        }
        self
    }

    /// The same page at its start, formatting every message with `words`.
    #[must_use]
    pub fn with_words(mut self, words: game_table::words::Words) -> Self {
        if words != self.words {
            self.words = words;
            self.restart();
        }
        self
    }

    pub(super) fn done_button(&self) -> String {
        format!(
            "button \"{}\"",
            self.words.format(&beryl_messages::Msg::prompt_done())
        )
    }
}
