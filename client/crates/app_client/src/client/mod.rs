//! The client core's two entry points, `Client::handle` and `Client::frame`, and the queues a
//! host drains after each frame (docs/vellum-3d.md, "The frame" and "Hosts"). Neither entry
//! point reads a clock, starts a thread, takes a lock or touches a file, so the same calls give
//! the same frames.

mod bug;
mod carry;
mod data;
mod editing;
mod effort;
mod event;
mod explain;
mod failure;
pub(crate) use crate::command::{Reply, Request, SessionCommand};
pub use event::Input;
pub use failure::Failure;
mod card_input;
mod drawing;
mod features;
#[doc(hidden)]
pub use features::internal_tests as feature_tests;
mod handoff;
mod hold;
mod menu;
mod retry;
pub use features::{FeatureInfo, composed_features, registered_features};
pub use retry::UpdateCheck;

use kit_ui::input::{Button, Input as DeviceInput, Key, KeyCode, KeyPhase, Pointer, PointerPhase};
use std::collections::VecDeque;

use vellum_protocol::GameUpdate;
use vellum_protocol::protocol::SessionId;
use vellum_protocol::script::{OwnTimings, Verb, own_timings};

use app_screens::screens::{Screen, bug_report, start, testing};
use game_hud::hud::banner;
use game_hud::prompts;
use game_play::play::Show;
use game_play::play::record::{Plant, ScriptRecord};
use game_table::faces::FaceList;
use game_table::table::{Table, Window};
use kit_base::data::Data;
use kit_frame::frame::{self, Frame, Sound, Wake};
use kit_ui::input::{FaceId, GlyphKey, Lifecycle, Tier};
use kit_ui::layout::Layer;
use std::sync::Arc;

mod actions;
mod analytics;
mod idle;
mod input;
mod input_tab;
mod inspect;
mod item_pickup;
mod lobby;
mod manual;
mod manual_overlays;
mod motion;
mod nav_input;
mod navigation;
pub use navigation::Focus;
mod background;
mod own;
mod performance;
mod pickup;
mod profiles;
mod refusal;
mod result;
mod screen;
mod scrolling;
mod stops;
mod story;
mod update_notice;
mod viewing;
mod words;

/// The platform a host runs on, as far as the client cares: where `Cmd` in a shortcut means
/// the Command key, and where it means Control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Platform {
    Mac,
    Other,
}

/// The sizes the client sets at startup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// The most resolved elements a frame holds.
    pub elements: usize,
    /// The most draw records a frame holds.
    pub draws: usize,
    /// The most bytes of element names a frame holds.
    pub name_bytes: usize,
}

impl Config {
    /// Sizes for the engine's largest board, so that no frame allocates (see `frame::DRAWS`).
    pub const LARGEST: Self = Self {
        elements: frame::ELEMENTS,
        draws: frame::DRAWS,
        name_bytes: frame::NAME_BYTES,
    };
}

/// The client core.
pub struct Client {
    frame: Frame,
    probe: Option<game_probe::explain::Probe>,
    stories: story::Stories,
    /// The host's window, with its layout class resolved.
    window: Window,
    /// The table and the scripts that lead it from view to view.
    show: Show,
    /// The flat layer: the screen, the sheet over it and the floats.
    layer: Layer,
    /// The registered features, their state and the open sheet route. They hold every screen's
    /// state, about 84 KB, so they are boxed: a client moved or built on the stack would
    /// otherwise take most of an iPhone main thread's 1 MB stack.
    features: Box<features::Features>,
    routes: input::Routes,
    settings: crate::settings::Settings,
    /// The session the latest view came from, which stop and concede commands name.
    session: Option<SessionId>,
    /// Timing shared by prompts and other steps the client plays itself.
    step_timings: OwnTimings,
    /// How many session views the client has been given.
    views: usize,
    /// The session reported a restored game before its first board arrived.
    resuming: bool,
    /// The host's platform, which says what `Cmd` in a shortcut means.
    platform: Platform,
    /// The `now` of the latest frame: the time of every input since, which has none of its own.
    now: u64,
    wake: Wake,
    requests: VecDeque<Request>,
    commands: VecDeque<SessionCommand>,
    tier: Tier,
    /// Whether the host has said memory is low (`Lifecycle::LowMemory`), which fixes the tier at
    /// Baseline.
    low_memory: bool,
    words: game_table::words::Words,
}

impl Client {
    #[must_use]
    pub fn new(data: Arc<Data>, config: Config) -> Self {
        let window = data.profiles.resolve_window(Window::default());
        let layer = Layer::with_icons(data.flat, Some(game_hud::mana_icons::icon));
        let mut frame = Frame::with_capacity(config.elements, config.draws, config.name_bytes);
        frame.labels = &game_hud::labels::GAME_LABELS;
        let table = Table::new(data, window);
        Self {
            frame,
            probe: None,
            stories: story::Stories::default(),
            window,
            show: Show::new(table),
            layer,
            features: Box::default(),
            routes: input::Routes::default(),
            settings: crate::settings::Settings::default(),
            session: None,
            step_timings: own_timings(),
            views: 0,
            resuming: false,
            platform: Platform::Mac,
            now: 0,
            wake: Wake::Never,
            requests: VecDeque::new(),
            commands: VecDeque::new(),
            tier: Tier::Baseline,
            low_memory: false,
            words: game_table::words::english(),
        }
    }

    /// Gives the table a source of cosmetic randomness, independent of the rules engine.
    pub fn set_tabletop_seed(&mut self, seed: u64) {
        self.show.set_tabletop_seed(seed);
    }

    /// The tuning data supplied by the host.
    pub fn data(&self) -> &Arc<Data> {
        self.show.table().data()
    }

    /// The visual tier frames are drawn in. It starts at Baseline (docs/vellum-3d.md, "Choosing a
    /// tier"), follows `Input::Tier`, and stays Baseline for the rest of the session once memory
    /// has run low.
    #[must_use]
    pub fn tier(&self) -> Tier {
        self.tier
    }

    /// The active language: the player's saved choice, or the host's system language if it is
    /// one of the six, else English.
    #[must_use]
    pub fn locale(&self) -> crate::settings::Locale {
        self.settings
            .locale
            .or(self.features.system_locale)
            .unwrap_or_default()
    }

    /// Whether the frame is showing the start screen.
    #[must_use]
    pub fn start_screen_shown(&self) -> bool {
        self.features.screen == Screen::Start
    }

    /// Takes a session update, a pointer or key event, a new surface or another input. An
    /// input has no time of its own: what it starts begins at the `now` of the next `frame`.
    /// This is where screens are rebuilt and laid out, and where text is shaped.
    pub fn handle(&mut self, input: Input) {
        match input {
            Input::Data(data) => self.set_data(data),
            Input::DataError(_) => self.show_data_error(),
            // The session thread caught a panic while it judged a fair deal or dealt the game:
            // no view will follow, so the start screen stops waiting, as for a refused start.
            Input::Failure(Failure::GameStopped) if self.features.start_dealing() => {
                self.start_refused();
            }
            Input::Failure(failure) => self.show_failure(failure),
            Input::Update(update) => self.take_game_update(update),
            Input::Reply(Reply::CardSearch(text, hits)) => self.take_token_hits(text, hits),
            Input::Reply(Reply::TableAct(reply)) => self.take_table_reply(reply),
            Input::Reply(Reply::Click(reply)) => self.take_click_reply(reply),
            Input::Reply(Reply::DecisionAction {
                decision,
                result: Err(_),
            }) => {
                if self.features.prompts.decision_action_rejected(decision) {
                    self.show_screen();
                }
            }
            Input::Lobby(update) => self.take_lobby(*update),
            Input::Reply(Reply::TableLobby(lobby)) => self.take_lobby_reply(lobby),
            Input::Reply(reply @ (Reply::TableOpen(_) | Reply::TableSaved(_))) => {
                self.take_entry_reply(reply);
            }
            Input::TableError(reason) => self.table_error(&reason),
            Input::VersionMismatch(reason) => self.version_mismatch(reason),
            Input::UpdateCheck(check) => self.update_check(check),
            Input::Updating(updating) => self.set_updating(updating),
            Input::Updated(serial) => self.set_updated(serial),
            Input::Version(serial) => self.set_version(serial),
            Input::Reply(Reply::DeckList(saved)) => self.take_saved_decks(saved),
            Input::Reply(Reply::DeckImport(imported)) => self.take_imported_deck(imported),
            Input::Reply(Reply::PlaygroundFound(text, card)) => {
                self.update_testing(&testing::Message::Found { text, card });
                self.show_screen();
            }
            Input::Reply(Reply::PlaygroundExamples(examples)) => {
                self.update_testing(&testing::Message::Examples(examples));
                self.show_screen();
            }
            Input::Reply(Reply::PlaygroundStarted(started)) => {
                self.update_dock(&testing::dock::Message::Started(started));
                self.show_screen();
            }
            Input::Settings(settings) => {
                let monitor_changed = self.settings.fps_monitor != settings.fps_monitor;
                self.settings = settings;
                self.apply_colourblind_setting();
                self.apply_motion();
                self.apply_font_scale();
                if monitor_changed {
                    self.apply_frame_monitor_setting();
                }
                self.send_stops();
                self.show_saved_effort();
                self.show_screen();
            }
            Input::Calibrated {
                level,
                brand,
                cores,
            } => self.take_calibration(level, brand, cores),
            Input::Agents(agents) => {
                self.update_start(&start::Message::Agents(
                    agents,
                    self.views == 0 && !self.resuming,
                ));
                self.show_screen();
            }
            Input::Recordings(recordings) => {
                self.update_testing(&testing::Message::Recordings(recordings));
                self.show_screen();
            }
            Input::Stories(sources) => self.set_stories(sources),
            Input::Telemetry(destination) => self.set_telemetry_destination(destination),
            Input::BugSaved(result) => {
                if self.update_bug(&bug_report::Message::Saved(result)) {
                    self.show_screen();
                }
            }
            Input::Device(event) => self.handle_device(event),
            Input::Cards(records) => {
                let list = FaceList::from_records(&records);
                self.show.faces_mut().replace(list);
            }
            Input::GameStarted { resumed: true, .. } if self.views == 0 => {
                self.resuming = true;
                self.update_start(&start::Message::NewSession { resuming: true });
                self.show_screen();
            }
            Input::GameStopped(_) => {
                if std::mem::take(&mut self.resuming) {
                    self.update_start(&start::Message::Open(Screen::Start));
                    self.show_screen();
                }
                self.show_failure(Failure::GameStopped);
            }
            Input::Reply(Reply::Started(Err(_))) => self.start_refused(),
            // Any other refusal raises no notice: it is usually a stale click, which the next
            // view corrects. The host journals it (`Feed::failed`).
            Input::Reply(_) | Input::Nudge | Input::GameStarted { .. } | Input::AiMove { .. } => {}
        }
        self.follow_entry();
        self.wake = Wake::Now;
    }

    /// Presses and releases Escape for the mouse's Back button going down and up.
    fn back_button(&mut self, pointer: Pointer) {
        let phase = match pointer.phase {
            PointerPhase::Down => KeyPhase::Down,
            PointerPhase::Up => KeyPhase::Up,
            _ => return,
        };
        self.key(Key {
            code: KeyCode::Escape,
            phase,
            modifiers: pointer.modifiers,
        });
    }

    fn handle_device(&mut self, event: DeviceInput) {
        if self.menu_location().is_some()
            && matches!(
                event,
                DeviceInput::Surface { .. }
                    | DeviceInput::Lifecycle(Lifecycle::Focused(false) | Lifecycle::Suspended)
            )
        {
            if let Some(menu) = &mut self.features.menu {
                menu.motion.pause();
                menu.pointer = None;
            }
            self.cancel_menu_press();
            self.cancel_interaction();
        }
        match event {
            // The Back button does what Escape does. Forward, pinch, rotate and dropped files
            // reach this point and the app has no use for them: MTG Arena has none of them.
            DeviceInput::Pointer(pointer) => match pointer.button {
                Button::Back => self.back_button(pointer),
                Button::Forward => {}
                _ if matches!(pointer.phase, PointerPhase::Magnify | PointerPhase::Rotate) => {}
                _ => self.point_hiding_focus(pointer),
            },
            DeviceInput::Key(key) => self.key(key),
            DeviceInput::Nav(_) | DeviceInput::Pad(_) => self.nav_input(event),
            DeviceInput::Platform { mac } => {
                self.platform = if mac { Platform::Mac } else { Platform::Other };
            }
            DeviceInput::Fullscreen(on) => self.window_mode_followed(on),
            DeviceInput::WindowSize { width, height } => self.window_size_followed(width, height),
            DeviceInput::Assets(asset) => self.asset_ready(asset),
            DeviceInput::Surface {
                size,
                scale,
                safe_area,
            } => {
                self.cancel_touch();
                self.resize(Window {
                    size_class: None,
                    size,
                    scale,
                    safe_area,
                });
            }
            DeviceInput::Text(_) | DeviceInput::Paste(_) => self.type_into(&event),
            DeviceInput::Tier(tier) => self.set_tier(tier),
            DeviceInput::Lifecycle(Lifecycle::LowMemory) => self.low_memory(),
            DeviceInput::Lifecycle(Lifecycle::Focused(focused)) => self.window_focused(focused),
            DeviceInput::Lifecycle(Lifecycle::Suspended) => {
                self.features.background.suspended = true;
            }
            DeviceInput::Lifecycle(Lifecycle::Resumed) => {
                self.features.background.suspended = false;
            }
            DeviceInput::FileDropped { .. } => {}
            DeviceInput::ReduceMotion(reduced) => self.system_motion(reduced),
            DeviceInput::Language(tag) => {
                let before = self.locale();
                self.features.system_locale = crate::settings::Locale::from_language_tag(&tag);
                if self.locale() != before {
                    self.show_screen();
                }
            }
        }
    }

    /// Applies a session update and lays out what its next frames will draw.
    fn take_game_update(&mut self, update: Box<GameUpdate>) {
        // Session numbers only grow, so a newer one is a game the client has not shown yet.
        let new_session = self.session.is_none_or(|shown| update.session > shown);
        if new_session {
            // The first live view can precede the list of opponents. In that
            // order Start has not yet been told to expect a resumed game.
            let resuming = self.views == 0
                && !self.features.analytics().match_chosen
                && self.features.menu.is_some()
                && start::in_progress(Some(&update.view));
            self.update_start(&start::Message::NewSession { resuming });
            self.features.companion_inspected = None;
        }
        self.resuming = false;
        self.views += 1;
        self.show.faces_mut().sync_view(&update.view);
        self.take_session(&update);
        if self.features.screen == Screen::Game && self.features.sheet.is_none() {
            // Reconciled buttons can keep their IDs when a new decision repeats their labels.
            let next = match &update.view.status {
                vellum_protocol::protocol::Status::Deciding { decision } => Some(decision.id),
                _ => None,
            };
            if self.features.prompts.decision() != next {
                self.cancel_interaction();
                self.features.catalog_focused = None;
                self.update_catalog(&game_hud::prompts::catalog::Message::Reset);
                self.layer.set_field(
                    game_hud::prompts::catalog::FIELD,
                    kit_ui::widgets::FieldState::default(),
                );
            }
        }
        self.features
            .prompts
            .take_view(&update, self.views, &mut self.show);
        self.prepare_pill(&update.view);
        self.receive_stops(&update);
        // The same view sent again says nothing new happened.
        let again = self
            .show
            .latest()
            .is_some_and(|latest| latest.view == update.view);
        if !again {
            self.features.log_history.take(&update.view, &self.words);
        }
        self.features.banner(banner::Prepare {
            layer: &mut self.layer,
            view: &update.view,
            words: &self.words,
        });
        self.show.push_update(update);
        // Prepare count labels and notices before playback.
        self.prepare_counts();
        self.prepare_notices();
        let (text, glyphs) = self.layer.text_and_glyphs();
        self.show.shape_badges(text, glyphs, self.window.scale);
        self.ask_analytics(new_session);
        self.show_screen();
        self.follow_attention();
    }

    /// Takes the tier the host's rate rule chose, unless memory has run low, after which the
    /// tier stays Baseline (docs/vellum-3d.md, "Choosing a tier").
    fn set_tier(&mut self, tier: Tier) {
        if !self.low_memory && self.tier != tier {
            self.tier = tier;
            // The FPS monitor names the tier.
            self.refresh_frame_rates();
        }
    }

    /// Memory is low (docs/vellum-3d.md, "Hosts": "Low memory"): forgets every full-size face,
    /// which the renderer has freed, and draws in the Baseline tier for the rest of the session.
    fn low_memory(&mut self) {
        self.low_memory = true;
        if self.tier != Tier::Baseline {
            self.tier = Tier::Baseline;
            self.refresh_frame_rates();
        }
        self.show.faces_mut().low_memory();
    }

    /// Whether the hud's floats (the life totals, pools, pile counts and notices) show: on the
    /// game screen and the manual table, including under the bug report (`table_shown`).
    fn hud_shown(&self) -> bool {
        matches!(self.features.screen, Screen::Game | Screen::Table) && self.table_shown()
    }

    /// Whether each frame records how its flat-layer elements look and the words of each line
    /// of text (`Frame::looking`), for the frame inspector.
    pub fn set_looking(&mut self, looking: bool) {
        self.wake = Wake::Now;
        self.frame.looking = looking;
    }

    /// Moves the clock on to `now`, in nanoseconds since the client started, for an input that
    /// arrives between frames at that time. An input otherwise takes the time of the last frame
    /// (`handle`), and a host that draws no frames while nothing moves can hand over a touch
    /// seconds after it: a tap that woke the app would seem held that long, and so would not
    /// count toward a double tap.
    pub fn catch_up(&mut self, now: u64) {
        self.now = self.now.max(now);
    }

    /// The spans and streaks the table shows.
    #[must_use]
    pub fn lit(&self) -> &game_play::light::Lit {
        self.show.lit()
    }

    /// The spans and streaks the table shows, for the marks and arrows a prompt begins and ends
    /// itself, timed by the session's `own_timings`.
    pub fn lit_mut(&mut self) -> &mut game_play::light::Lit {
        self.wake = Wake::Now;
        self.show.lit_mut()
    }

    /// Lays the table and the flat layer out in a window of a new size, scale or safe area.
    fn resize(&mut self, window: Window) {
        self.cancel_gesture();
        self.routes.scrolling.cancel();
        let previous_scale = self.window.scale;
        self.window = self.data().profiles.resolve_window(window);
        let window = self.layout_window();
        self.show.resize(window);
        if (previous_scale - window.scale).abs() > f32::EPSILON {
            self.restart_story();
        }
        self.layer.resize(window);
        self.place_data_error();
        self.place_failure();
        self.refresh_frame_rates();
        self.show_gear();
        self.prepare_resized();
        if self.show.badges_mut().shaped() {
            let glyphs = self.layer.glyphs_mut();
            (self.show.badges_mut()).rescale(window.scale, glyphs);
        }
        // A new size builds a shown screen again, which places its shown objects too: a phone's
        // screens span the window, which the keyboard shortens. Before anything is shown, as at
        // the host's first surface, the first update or the agents build it.
        if self.layer.showing() || self.features.screen == Screen::Gallery {
            self.show_screen();
        } else {
            self.place_shown();
        }
        // The system keyboard shortens a phone's window after a field takes the focus.
        self.reveal_edited();
    }

    /// From now on, keeps a record of every script the client is given, for the interface
    /// checks (`Show::record`).
    pub fn record(&mut self) {
        self.show.record();
        self.features.prompts.record();
    }

    /// Every step the prompts have made themselves since `record` was called, in order.
    #[must_use]
    pub fn own_history(&self) -> &[prompts::OwnRecord] {
        self.features.prompts.history()
    }

    /// The record of every script given since `record` was called, in order.
    #[must_use]
    pub fn history(&self) -> &[ScriptRecord] {
        self.show.history()
    }

    /// Plants a fault in a script not given yet, to test the interface checks.
    pub fn plant(&mut self, plant: Plant) {
        self.show.plant(plant);
    }

    /// When the first notice shown or to be shown ends, as of the last `frame`, if there is one
    /// (`Show::notice_end`).
    #[must_use]
    pub fn notice_end(&self) -> Option<u64> {
        self.show
            .notice_end()
            .map(|end| self.features.bug().frame_time(end))
    }

    /// The frame the last `frame` made, without making another: what the host read back, for
    /// the element tree a bug report keeps beside its picture.
    #[must_use]
    pub fn last_frame(&self) -> &Frame {
        &self.frame
    }

    /// Whether a click on a prompt has been sent and the session has not yet replied, during
    /// which the prompt's controls wait for the reply.
    #[must_use]
    pub fn waiting_for_reply(&self) -> bool {
        self.features.prompts.waiting_for_reply()
    }

    /// Whether every script given to the table has played out, as of the last `frame`.
    #[must_use]
    pub fn settled(&self) -> bool {
        self.show.settled()
    }

    /// The pointer on the table, for tests that read the held card's lean.
    #[must_use]
    pub fn pointer(&self) -> &game_play::pointer::Pointer {
        self.show.pointer()
    }

    /// The flat layer, for tests that show an element of their own in place of the screen. The
    /// next change of screen, sheet or settings shows the screen again.
    pub fn layer_mut(&mut self) -> &mut Layer {
        self.wake = Wake::Now;
        &mut self.layer
    }

    /// The table, for tests and tools that read the camera.
    #[must_use]
    pub fn table(&self) -> &Table {
        self.show.table()
    }

    /// When the next frame is needed: as of the last call to `frame`, or `Now` once an input
    /// has arrived since, because any input ends the wait.
    #[must_use]
    pub fn wake(&self) -> Wake {
        if self.story_moving() {
            Wake::Now
        } else {
            self.wake.or_at(self.features.next_frame())
        }
    }

    /// When to paint a live frame, including visual effects that never delay play.
    #[must_use]
    pub fn display_wake(&self) -> Wake {
        if self.features.opening.coin_moving
            || self.features.banner_state().thinking()
            || self.features.update_notice.turning()
            || self.frame.ambient_motion
        {
            Wake::Now
        } else {
            let banner = if self.bug_open() {
                None
            } else {
                self.features
                    .banner_state()
                    .hide_at(self.show.table().data().hud)
                    .map(|at| self.features.bug().frame_time(at))
            };
            self.wake().or_at(banner)
        }
    }

    /// The next verb that a script played as an instant change because it is not built yet,
    /// each verb returned once, for the host to log.
    pub fn next_unbuilt(&mut self) -> Option<Verb> {
        self.show.next_unbuilt()
    }

    /// How many script steps the table played over could not take so far; each made the step
    /// after it place the whole table instead of moving its cards.
    #[must_use]
    pub fn unplaced(&self) -> usize {
        self.show.unplaced()
    }

    /// The verbs of the script playing as of the last `frame`, for the host's log of late
    /// frames.
    pub fn playing_verbs(&self) -> impl Iterator<Item = Verb> + '_ {
        let verbs = self.show.playing_verbs();
        Verb::ALL
            .iter()
            .enumerate()
            .filter(move |(index, _)| verbs & (1 << index) != 0)
            .map(|(_, verb)| *verb)
    }

    /// The sounds that begin in the last frame made (`Frame::sounds`), for the host to play.
    #[must_use]
    pub fn sounds(&self) -> &[Sound] {
        &self.frame.sounds
    }

    /// The next thing the client asks of the platform, if any.
    pub fn next_request(&mut self) -> Option<Request> {
        self.requests.pop_front()
    }

    /// The next command for the session, if any. The host sends it to the session thread and
    /// passes the answer back as `Input::Reply`.
    pub fn next_command(&mut self) -> Option<SessionCommand> {
        self.commands.pop_front()
    }

    /// The surface the client last laid out, in logical points.
    #[must_use]
    pub fn surface_size(&self) -> kit_ui::input::Size {
        self.window.size
    }

    /// Physical pixels per logical point, used to prepare icons and prewarm text for the surface.
    #[must_use]
    pub fn surface_scale(&self) -> f32 {
        self.window.scale
    }

    /// The glyphs that laid-out text needs and no atlas page holds yet. Each is returned once.
    /// The host hands them to the rasterizer.
    pub fn wanted_glyphs(&mut self) -> impl Iterator<Item = GlyphKey> + '_ {
        let story = self.stories.wanted_glyphs();
        self.layer.glyphs_mut().drain_wanted().chain(story)
    }

    /// The faces a card being read needs at full size and has not been asked for yet (a card in
    /// the inspector). Each is returned once. The host hands them to its asset workers, which
    /// report each one's full-size layer as an `AssetReady::Face`.
    pub fn wanted_faces(&mut self) -> impl Iterator<Item = FaceId> + '_ {
        let story = self.active_story_faces();
        let preview = story.then(|| {
            self.stories
                .board_mut()
                .expect("active story board")
                .wanted_faces()
        });
        let main = (!story).then(|| self.show.faces_mut().drain_wanted());
        main.into_iter()
            .flatten()
            .chain(preview.into_iter().flatten())
    }

    /// The faces the table shows at full size now (`Faces::shown_full`), whose full-size layers
    /// the host's asset workers reuse last. None while a story's board is shown.
    #[must_use]
    pub fn shown_full_faces(&self) -> &[FaceId] {
        if self.active_story_faces() {
            &[]
        } else {
            self.show.faces().shown_full()
        }
    }
}
