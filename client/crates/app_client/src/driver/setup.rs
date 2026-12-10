//! Starts the replay driver in a window using the same data as the client.

use std::sync::Arc;

use kit_base::data::Data;
use kit_ui::input::{AssetReady, Input as DeviceInput, Size, Tier, Window};
use vellum_protocol::{card_records::CardRecords, protocol::Side};

use super::{Capture, Client, Config, Cues, DriverError, Page, Recording, Responses, TICK};
use crate::client::{Input, SessionCommand};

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
            font_scale: crate::settings::FontScale::Normal,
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
            commands: Vec::new(),
            glyphs: Vec::new(),
            fallback_font,
            missing_character: None,
            stories: Arc::default(),
            stub_atlas: true,
            render_state: super::RenderState::Dirty,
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

    /// Gives the client the recording's initial inputs and views. Text tools supply stub atlas
    /// cells and face layers. A host that draws supplies the actual uploads.
    pub(super) fn begin(&mut self) -> Result<(), crate::FontError> {
        if let Some(font) = &self.fallback_font {
            self.client.register_font_bytes(Arc::clone(font))?;
        }
        self.client.set_words(self.words.clone());
        if self.capture != Capture::None {
            self.client.record();
        }
        if self.capture == Capture::Explanation {
            self.client.enable_explanation();
        }
        self.client.set_catch_up(self.catch_up);
        let colourblind = self.recording.colourblind();
        let effort = self.recording.effort();
        if colourblind.is_some()
            || effort.is_some()
            || self.font_scale != crate::settings::FontScale::Normal
        {
            let defaults = crate::settings::Settings::default();
            let (own, calibrated) = effort.unwrap_or_default();
            self.give(Input::Settings(crate::settings::Settings {
                colourblind: colourblind.unwrap_or(defaults.colourblind),
                font_scale: self.font_scale,
                effort: own,
                calibrated_effort: calibrated,
                ..defaults
            }));
        }
        for plant in &self.plants {
            self.client.plant(*plant);
        }
        if self.tier != Tier::Baseline {
            self.give(Input::Device(DeviceInput::Tier(self.tier)));
        }
        self.give(Input::Device(DeviceInput::Surface {
            size: self.size,
            scale: self.scale,
            safe_area: self.safe_area,
        }));
        if let Some(cards) = &self.cards {
            self.give(Input::Cards(Box::new(CardRecords::clone(cards))));
            if self.stub_atlas {
                let ready: Vec<AssetReady> = self.client.faces().all_ready().collect();
                for ready in ready {
                    self.give(Input::Device(DeviceInput::Assets(ready)));
                }
            }
        }
        if !self.stories.is_empty() {
            self.give(Input::Stories(Arc::clone(&self.stories)));
        }
        if self.stub_atlas {
            self.give(Input::Device(DeviceInput::Assets(
                super::stub_client_icons(self.scale, &self.client.data().profiles),
            )));
        }
        for ready in self.glyphs.clone() {
            self.give(Input::Device(DeviceInput::Assets(ready)));
        }
        if let Some(names) = self.recording.recordings() {
            self.give(Input::Recordings(names));
        }
        for press in self.recording.opens() {
            self.client.dispatch(&press);
        }
        if let Some(handoff) = self.recording.handoff() {
            self.client.apply_handoff(handoff);
        }
        for lobby in self.recording.lobbies() {
            self.give(Input::Lobby(Box::new(lobby)));
        }
        self.release();
        // After the first views, as the live app sends them once it has resumed a game, so
        // that a recording of a game stays on the game screen and one with no views shows the
        // start screen. Every recording the web's fixtures share answers `list_agents`. The
        // saved tables come first, as the live app sends them, so that the start screen's
        // first frame lists them.
        if let Ok(Some(agents)) = self.recording.agents() {
            if let Ok(saved) = self.responses.answer(&SessionCommand::TableSaved) {
                self.give(Input::Reply(saved.reply));
            }
            self.give(Input::Agents(agents));
        }
        for failure in self.recording.failures() {
            self.give(Input::Failure(failure));
        }
        for input in self.recording.version_checks() {
            self.give(input);
        }
        for input in self.recording.updates() {
            self.give(input);
        }
        self.render();
        Ok(())
    }

    pub(super) fn restart(&mut self) {
        self.client = Client::new(Arc::clone(self.client.data()), Config::LARGEST);
        self.responses = Responses::shared(Arc::clone(&self.recording));
        self.now = 0;
        self.render_state = super::RenderState::Dirty;
        self.released = 0;
        self.batch = 0;
        self.rest_since = None;
        self.cues.next = 0;
        self.inputs.clear();
        self.given_at.clear();
        self.commands.clear();
        self.begin()
            .expect("the replay font was already registered");
    }

    pub(super) fn done_button(&self) -> String {
        format!(
            "button \"{}\"",
            self.words.format(&vellum_messages::Msg::prompt_done())
        )
    }
}
