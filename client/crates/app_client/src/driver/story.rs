//! Story inputs read from the driver, and authored settings rendered by the same feature.

use std::sync::Arc;

use kit_probe::agent::{TreeOptions, tree};

use super::Page;

impl Page {
    /// The stories its host makes available to the gallery and testing screens.
    #[must_use]
    pub fn with_stories(mut self, stories: Arc<[crate::stories::Source]>) -> Self {
        self.stories = stories;
        self.restart();
        self
    }

    /// Applies the driver actions stored at a captured story's moment.
    ///
    /// # Errors
    ///
    /// If an action is invalid or its locator cannot be reached.
    pub fn story_actions(&mut self, actions: &[String]) -> Result<(), String> {
        for action in actions {
            let parsed = action
                .parse::<super::Action>()
                .map_err(|why| why.to_string())?;
            if let super::Action::Type(locator, words) = &parsed
                && self
                    .try_find(locator)
                    .is_ok_and(|field| field.state.has(kit_frame::frame::StateBits::FOCUSED))
            {
                use kit_ui::input::{Input as DeviceInput, TextChange};

                self.give_input(crate::Input::Device(DeviceInput::Text(TextChange::Insert(
                    words.clone(),
                ))));
            } else {
                self.try_act(&parsed).map_err(|why| why.to_string())?;
            }
        }
        Ok(())
    }

    /// Prints the current state of a registered feature, by id.
    #[must_use]
    pub fn feature_state(&self, id: &str) -> Option<String> {
        self.client.feature_state(id)
    }

    /// The tree printout of the present frame.
    pub fn tree(&mut self) -> String {
        let frame = self.frame();
        tree(frame, &TreeOptions::default()).expect("the whole tree needs no locator")
    }
}

pub use playback::{settings_element, settings_element_with_words, settings_story_font_scale};

mod playback {
    use std::sync::Arc;

    use app_screens::screens::{
        Screen,
        settings::{self, SettingsSheet},
    };
    #[cfg(feature = "stories")]
    use game_probe::story::Capture;
    use game_probe::story::SettingsStory;
    use game_table::profiles::Profile;
    use kit_base::{data::Data, geometry::Window};
    #[cfg(feature = "stories")]
    use kit_probe::agent::Judged;
    use kit_scene::Feature;
    use kit_ui::element::Element;

    use crate::driver::Page;
    #[cfg(feature = "stories")]
    use crate::driver::{Checked, Duration, Moment};
    use crate::settings::{Named, Settings};

    impl Page {
        /// A portable capture of the current instant, including the client inputs that led to it.
        #[must_use]
        #[cfg(feature = "stories")]
        pub fn capture(&self) -> Capture {
            Capture {
                source: self.name.clone(),
                at: self.now,
                seat: self.seat,
                scale: self.scale,
                catch_up: self.catch_up,
                messages: self.recording.0.clone(),
                story_catalog: Some(self.stories.clone()),
                end_press: self.cues.end_press.clone(),
                actions: Vec::new(),
            }
        }

        /// Marks the instant a table story exposes as its start and end.
        #[must_use]
        #[cfg(feature = "stories")]
        pub fn with_story_moment(mut self, at: u64) -> Self {
            self.story_moment = Some(at);
            self
        }

        #[must_use]
        #[cfg(feature = "stories")]
        pub fn story_moment(&self) -> Option<u64> {
            self.story_moment
        }

        /// Checks only the instant a captured table story exposes.
        #[cfg(feature = "stories")]
        pub fn check_story(&mut self) -> Option<Checked> {
            self.check_story_observing(|_| {})
        }

        /// Checks the captured instant and lets an inspector observe its frame.
        #[cfg(feature = "stories")]
        pub fn check_story_observing(
            &mut self,
            observe: impl FnOnce(&kit_frame::frame::Frame),
        ) -> Option<Checked> {
            let moment = Moment::At(Duration(self.story_moment?));
            self.set_looking(true);
            self.seek(&moment).ok()?;
            let context = self.context();
            let at_rest = self.client.wake() == kit_frame::frame::Wake::Never;
            self.frame();
            let frame = self.client.last_frame();
            observe(frame);
            let mut judged = Judged::default();
            judged.frame(frame, &context);
            game_probe::agent::count_frame(&mut judged, frame);
            let mut faults = game_probe::agent::check(frame, &context);
            judged.add(
                kit_probe::agent::Rule::Navigable,
                self.check_navigation(&context, &mut faults),
            );
            if at_rest {
                let awaiting = self.client.pointer().awaiting_play();
                for (index, element) in frame.resolved.iter().enumerate() {
                    // Aim arrows to the pointer carry `MOVING` so `lines-hold` skips them even
                    // when no animation is running. A card dropped out of the hand waits where
                    // it was let go, drawn as moving, while the choice among its ways is open.
                    let waiting = element.role == kit_frame::frame::Role::Card
                        && awaiting.is_some_and(|slot| element.id.0 as usize == slot);
                    if element.role != kit_frame::frame::Role::Arrow
                        && !waiting
                        && element.state.has(kit_frame::frame::StateBits::MOVING)
                    {
                        let locator = kit_probe::agent::tree::locator_of(frame, index as u32);
                        let rect = kit_scene::hit::bounds(element);
                        let subject = kit_probe::agent::Subject { locator, rect };
                        let message = format!(
                            "{} is still marked moving while the scene is at rest",
                            subject.describe()
                        );
                        faults.push(kit_probe::agent::Fault {
                            rule: kit_probe::agent::Rule::RestPlacement,
                            elements: vec![subject],
                            at: context.at,
                            message,
                        });
                    }
                }
            }
            Some(Checked {
                faults,
                frames: 1,
                visibility_only_frames: 0,
                line_pairs: 0,
                judged,
            })
        }

        /// The view of a registered feature that has a standalone mount at this moment.
        pub fn feature_element(&mut self, id: &str) -> Option<Element> {
            self.client.feature_element(id)
        }

        /// The settings sheet's transient state and the settings and screen its view reads.
        #[must_use]
        #[cfg(feature = "stories")]
        pub fn settings_story(&self) -> SettingsStory {
            self.client.settings_story()
        }
    }

    /// The commit a settings story shows when it says `build shown`.
    const SAMPLE_COMMIT: &str = "0123abc4def56789012345678901234567890123";

    /// Draws an authored settings story using the registered settings feature's view function.
    #[must_use]
    pub fn settings_element(input: &SettingsStory, window: Window, data: &Arc<Data>) -> Element {
        settings_element_with_words(input, window, data, game_table::words::english())
    }

    /// Reads the interface font scale recorded in a settings story.
    #[must_use]
    pub fn settings_story_font_scale(input: &SettingsStory) -> crate::settings::FontScale {
        input
            .choice("font-scale")
            .and_then(crate::settings::FontScale::from_name)
            .unwrap_or_default()
    }

    /// Draws an authored settings story formatting its labels with `words`.
    #[must_use]
    pub fn settings_element_with_words(
        input: &SettingsStory,
        window: Window,
        data: &Arc<Data>,
        words: game_table::words::Words,
    ) -> Element {
        fn chosen<T: Named>(input: &SettingsStory, key: &str, default: T) -> T {
            input.choice(key).and_then(T::from_name).unwrap_or(default)
        }
        let mut settings = Settings::default().screen();
        for (value, given) in [
            (&mut settings.master, input.master),
            (&mut settings.music, input.music),
            (&mut settings.effects, input.effects),
        ] {
            *value = given.unwrap_or(*value);
        }
        for (value, given) in [
            (&mut settings.muted, input.muted),
            (&mut settings.mute_in_background, input.mute_in_background),
            (&mut settings.full_control, input.full_control),
            (&mut settings.auto_tap, input.auto_tap),
            (&mut settings.auto_order, input.auto_order),
            (&mut settings.auto_replacement, input.auto_replacement),
            (
                &mut settings.collect_crash_reports,
                input.collect_crash_reports,
            ),
            (
                &mut settings.collect_gameplay_logs,
                input.collect_gameplay_logs,
            ),
            (&mut settings.colourblind, input.colourblind),
            (&mut settings.fps_monitor, input.fps_monitor),
        ] {
            *value = given.unwrap_or(*value);
        }
        settings.graphics = chosen(input, "graphics", settings.graphics);
        settings.locale = chosen(input, "locale", settings.locale);
        settings.fps_limit = chosen(input, "fps-limit", settings.fps_limit);
        settings.window_mode = chosen(input, "window-mode", settings.window_mode);
        settings.render_scale = chosen(input, "render-scale", settings.render_scale);
        settings.window_size = chosen(input, "window-size", settings.window_size);
        settings.font_scale = settings_story_font_scale(input);
        settings.reduce_motion = chosen(input, "reduce-motion", settings.reduce_motion);
        let screen = Screen::ALL
            .into_iter()
            .find(|screen| Some(screen.name()) == input.screen.as_deref())
            .unwrap_or(Screen::Game);
        let input_tab = settings_story_input_tab(input, &words);
        SettingsSheet::view(
            &settings::State {
                dropdown: None,
                input_group: None,
                confirm_concede: input.confirm_concede,
                enhanced_unavailable: input.enhanced_available == Some(false),
                tab: input
                    .tab
                    .as_deref()
                    .and_then(settings::Tab::from_name)
                    .unwrap_or_default(),
                languages_open: input.languages_open,
                info: input.info.as_deref().and_then(settings::Info::from_name),
                build: (input.choice("build") == Some("shown")).then_some(SAMPLE_COMMIT),
            },
            settings::Inputs {
                presentation: settings::Presentation::Sheet,
                window,
                words,
                screen,
                settings,
                game_over: input.game_over,
                can_delegate: input.deciding,
                layout: settings::Layout::new(Profile::for_window(&data.profiles, window)),
                data: Arc::clone(data),
                input: input.input.clone(),
                input_tab,
                mac: true,
            },
        )
    }

    fn settings_story_input_tab(
        input: &SettingsStory,
        words: &game_table::words::Words,
    ) -> settings::InputTabState {
        use kit_scene::rebinds::Device;
        match input.choice("input-state") {
            Some("capture-key") => settings::InputTabState {
                capture: Some(("inspect".into(), Device::Keyboard)),
                ..Default::default()
            },
            Some("capture-button") => settings::InputTabState {
                capture: Some(("inspect".into(), Device::Controller)),
                ..Default::default()
            },
            Some("conflict") => settings::InputTabState {
                conflict: Some(("inspect".into(), Device::Keyboard)),
                notice: Some(words.format(&vellum_messages::Msg::screen_input_conflict(
                    "Primary", "Space",
                ))),
                ..Default::default()
            },
            _ => settings::InputTabState::default(),
        }
    }
}
