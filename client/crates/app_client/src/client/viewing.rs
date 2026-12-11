//! Routes the pile viewer and the opening's playback to the session and the table.

use game_hud::{inspect::Viewed, screens::opening};
use glam::Vec2;
use vellum_protocol::prompt::{PartName, Purpose};
use vellum_protocol::protocol::{Declaration, ObjectId, SessionId, Side, ZoneName};
use vellum_protocol::script::OwnStep;
use vellum_protocol::{GameUpdate, PlayerView};

use super::Client;
use app_screens::screens::Screen;
use game_hud::hud::HudIn;
use game_hud::hud::steps;
use game_hud::hud::viewer::{Playback, RevealedFace};
use game_play::light::Span;
use game_play::verbs::Interval;
use game_table::table::{Moves, Place, PromptCover, Relaid, Window, has_attachments};
use kit_base::pose::Curve;
use kit_frame::frame::{ElementId, Place as FramePlace, ShowPlacement};

/// Nanoseconds in a millisecond, as the session's step timings are written in milliseconds.
const NS_PER_MS: f64 = 1_000_000.0;

/// How the hand the opening shows moves after a mulligan.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Mulligan {
    /// Whether the opening shows a hand dealt after a mulligan (`opening::redealt`).
    pub redealt: bool,
    /// Whether the hand the opening shows is going back to the library (`opening::mulliganing`).
    pub leaving: bool,
}

impl Mulligan {
    /// How the hand moves while the opening is `shown`, and not at all once it has closed.
    pub fn of(input: &HudIn, shown: bool) -> Self {
        Self {
            redealt: shown && opening::redealt(input),
            leaving: shown && opening::mulliganing(input),
        }
    }
}

/// Playback of the opening screen and its coin flip.
#[derive(Debug, Default)]
pub(super) struct Opening {
    pub shown: bool,
    pub mulligan: Mulligan,
    session: Option<SessionId>,
    reveal: Reveal,
    motion: Option<(opening::coin::Motion, u64)>,
    pub coin_element: Option<ElementId>,
    pub coin_moving: bool,
    views_shown: usize,
}

impl Opening {
    /// Records whether the opening is shown, and how its hand moves after a mulligan.
    pub fn show(&mut self, shown: bool, mulligan: Mulligan) {
        self.shown = shown;
        self.mulligan = mulligan;
    }
}

/// Card boxes from the entire screen, including the opening, prompts and pile viewers.
#[derive(Debug, Default)]
pub(super) struct ScreenCards {
    placements: Vec<ShowPlacement>,
    was_opening: bool,
    laid_in: Option<Window>,
    /// The purpose and part of the prompt open when a battlefield viewer opened.
    /// The viewer closes once that prompt ends.
    row_prompt: Option<(Purpose, PartName)>,
    /// Which private look the game screen has mounted.
    seen: Option<(usize, usize)>,
}

/// The opponent's choice of starting player is held back during the opening's first spin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Reveal {
    #[default]
    Before,
    Spinning {
        until: u64,
    },
    Landed,
}

impl Opening {
    /// Starts the web coin's next motion when the opening first appears or its result changes.
    /// A locally won flip spins while Play and Draw are offered. An opponent's choice is held
    /// back for `flip_ms`, even if it has already arrived.
    pub(super) fn update(&mut self, update: Option<&GameUpdate>, now: u64, flip_ms: f32) {
        let update = update.filter(|update| opening::in_opening(&update.view));
        let session = update.map(|update| update.session);
        if session != self.session {
            self.session = session;
            self.reveal = Reveal::Before;
            self.motion = None;
        }
        let Some(view) = update.map(|update| &update.view) else {
            return;
        };
        if self.reveal == Reveal::Before {
            let you = view.players.you();
            self.reveal = if view.turn.flip_winner == Some(Side::OPPONENT)
                && you.mulligans == 0
                && you.mulligan == Declaration::Undeclared
            {
                Reveal::Spinning {
                    until: now + ns(flip_ms),
                }
            } else {
                Reveal::Landed
            };
        }
        let spinning = self.spinning(now);
        let motion = if !spinning && view.turn.starting.is_some() {
            opening::coin::Motion::Land
        } else if opening::opponent_choosing(view, spinning) {
            opening::coin::Motion::Rock
        } else {
            opening::coin::Motion::Spin
        };
        if self.motion.is_none_or(|(previous, _)| previous != motion) {
            self.motion = Some((motion, now));
        }
    }

    /// Whether the opening's coin still spins at `now`.
    pub(super) fn spinning(&self, now: u64) -> bool {
        self.spin_due().is_some_and(|until| now < until)
    }

    /// Whether `show` has just finished a script whose view changes the opening screen, so
    /// `viewing_frame` must rebuild the screen and place the opening's boxes on the next frame
    /// before opening prompts become pressable.
    pub(super) fn view_pending(&self, show: &game_play::play::Show) -> bool {
        if show.views_shown() == self.views_shown {
            return false;
        }
        let was_opening = self.shown || show.table().hand_away();
        let played = show.shown().map(|update| &update.view);
        was_opening || played.is_some_and(opening::in_opening)
    }

    /// When the opening's coin stops spinning, while it spins.
    pub(super) fn spin_due(&self) -> Option<u64> {
        match self.reveal {
            Reveal::Spinning { until } => Some(until),
            Reveal::Before | Reveal::Landed => None,
        }
    }
    fn land(&mut self, now: u64) -> bool {
        if self.spin_due().is_some_and(|until| now >= until) {
            self.reveal = Reveal::Landed;
            return true;
        }
        false
    }
}

/// How the opening's cards glide between its hand and its slots: the web interface's
/// `cubic-bezier(0.2, 0.7, 0.3, 1)` (`ui/src/screens/glide.ts`), quick and slowing as it
/// arrives.
const GLIDE: Curve = Curve {
    x1: 0.2,
    y1: 0.7,
    x2: 0.3,
    y2: 1.0,
};

/// Converts milliseconds to nanoseconds.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a move lasts well under a second"
)]
fn ns(ms: f32) -> u64 {
    (f64::from(ms) * NS_PER_MS) as u64
}

impl Client {
    /// When the table came to rest after the last script to end, in nanoseconds since the client
    /// started, however the frames fell. A private browser rests when playback reaches it.
    #[must_use]
    pub fn rested(&self) -> u64 {
        let now = self.features.bug().table_time(self.now);
        self.features.bug().frame_time(
            self.show
                .seen_cards_at(now)
                .unwrap_or_else(|| self.show.rested()),
        )
    }

    pub(super) fn sync_seen_cards(&mut self, now: u64) {
        if self.seen_cards_need_layout(now) {
            self.features.screen_cards.seen = self.show.seen_cards(now).map(|(key, _)| key);
            self.show_screen();
        }
    }

    pub(super) fn seen_cards_need_layout(&self, now: u64) -> bool {
        self.features.screen_cards.seen != self.show.seen_cards(now).map(|(key, _)| key)
    }

    pub(crate) fn seen_cards_mounted(&self) -> bool {
        self.features.screen_cards.seen.is_some()
    }

    pub(super) fn seen_cards_view(&self) -> Option<kit_ui::element::Element> {
        let now = self.features.bug().table_time(self.now);
        let (_, look) = self.show.seen_cards(now)?;
        game_hud::hud::viewer::seen_cards(
            self.show.table().profile(),
            self.show.faces().list(),
            look,
            &self.words,
        )
    }

    pub(super) fn acknowledge_seen_cards(&mut self) {
        let now = self.features.bug().table_time(self.now);
        if self.show.acknowledge_seen_cards(now) {
            self.sync_seen_cards(now);
            self.wake = kit_frame::frame::Wake::Now;
        }
    }

    /// Opens `viewed` (resetting viewer search and order), or closes the viewer with `None`.
    pub(super) fn view(&mut self, viewed: Option<Viewed>) {
        let mut revealed = Vec::new();
        if viewed == Some(Viewed::Revealed) {
            revealed = self.revealed_faces();
            if revealed.is_empty() {
                return;
            }
        }
        self.features
            .update_table(game_manual::features::table::Change::ResetViewer);
        self.layer.set_field(
            game_manual::manual::viewers::SEARCH,
            kit_ui::widgets::FieldState::default(),
        );
        self.features
            .inspect(&game_hud::hud::inspector::Message::Pin(None));
        self.features.screen_cards.row_prompt = self.prompt_key();
        self.features.show_viewer(viewed, revealed);
        self.show_screen();
        self.wake = kit_frame::frame::Wake::Now;
    }

    /// The purpose and part of the open prompt, which say when it ends.
    fn prompt_key(&self) -> Option<(Purpose, PartName)> {
        (self.features.prompts.current()).map(|prompt| (prompt.purpose, prompt.part))
    }

    /// Puts the Revealed Cards pile away: each face in it leaves now, and its viewer closes.
    pub(super) fn dismiss_revealed(&mut self) {
        let now = Interval {
            from: self.now,
            to: self.now,
        };
        let lit = self.show.lit_mut();
        for index in 0..lit.open().len() {
            let open = lit.open()[index];
            if matches!(open.span, Span::Revealed { .. }) && open.ends.is_none() {
                lit.end(&open.span, now);
            }
        }
        if self.features.viewer().open() == Some(Viewed::Revealed) {
            self.view(None);
        }
    }

    /// The faces the Revealed Cards pile holds now, the first revealed first.
    fn revealed_faces(&self) -> Vec<RevealedFace> {
        let lit = self.show.lit();
        (lit.open().iter())
            .filter(|open| open.ends.is_none())
            .filter_map(|open| match open.span {
                Span::Revealed { slot, .. } => Some(slot),
                _ => None,
            })
            .filter_map(|slot| {
                let object = self.show.table().revealed(slot)?;
                let name = object.name.clone().unwrap_or_default();
                let face = self.show.faces().list().find(&name);
                Some(RevealedFace { slot, name, face })
            })
            .collect()
    }

    /// Hands the table the boxes the screen now shows cards in, after the screen was laid out
    /// or scrolled. A card moves into its box and back as the tray's cards move into the tray
    /// and back (`OwnStep::TrayLifts` and `OwnStep::TrayLetGo`), the steps a client makes
    /// itself that carry cards off the table to be looked at.
    pub(super) fn place_shown(&mut self) {
        let placements = &mut self.features.screen_cards.placements;
        placements.clear();
        self.layer
            .visit_shows(|placement| placements.push(placement));
        let timing = |step: OwnStep| {
            (self.step_timings.entries.iter())
                .find(|entry| entry.step == step)
                .map_or((0, Curve::EASE_OUT), |entry| {
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "a step lasts well under a second"
                    )]
                    let length = (entry.timing.duration * NS_PER_MS) as u64;
                    (length, game_play::named_curve(entry.timing.curve))
                })
        };
        // The kept opening hand drops from the opening screen into the hand in about an eighth
        // of a second, slowing as it lands (the web's `KEPT` in `ui/src/stage/arrive.ts`), and
        // while the opening is shown a card clicked into a slot under the hand, or back, glides
        // there as the web's `useGlide` moves it. A new window lays the opening out again, and
        // its cards stand at once in their new places.
        let closed = self.features.screen_cards.was_opening && !self.features.opening.shown;
        let window = self.layout_window();
        let resized = self
            .features
            .screen_cards
            .laid_in
            .is_some_and(|laid| laid != window);
        self.features.screen_cards.was_opening = self.features.opening.shown;
        self.features.screen_cards.laid_in = Some(window);
        let opening = self.data().shown.opening;
        // A mulligan's hand leaves its boxes while the opening is still shown, and drops to
        // the hand's place under the window, quickening as Arena's does.
        let back = if closed {
            (ns(opening.kept_ms), Curve::EASE_OUT)
        } else if self.features.opening.shown && self.features.opening.mulligan.leaving {
            (ns(opening.away_ms), Curve::EASE_IN)
        } else {
            timing(OwnStep::TrayLetGo)
        };
        let relaid = (self.features.opening.shown && !resized).then_some(Relaid {
            cross: (ns(opening.cross_ms), GLIDE),
            shift: (ns(opening.shift_ms), GLIDE),
        });
        // A card the opening shows stands in its box at once, as the web's opening draws its own
        // copy of each card in place rather than moving the table's card there, except the
        // hand dealt after a mulligan, which rises into its fan from under the window as
        // Arena's does.
        let into =
            if self.features.opening.shown && self.features.opening.mulligan.redealt && !resized {
                (ns(opening.dealt_ms), GLIDE)
            } else if self.features.opening.shown {
                (0, Curve::EASE_OUT)
            } else {
                timing(OwnStep::TrayLifts { sorted: false })
            };
        let moves = Moves { into, back, relaid };
        // A pile's viewer covers the table, and so do the guided start's opening, the banner of a
        // frozen table and a sheet that replaces the table (such as Settings), whose cards take no
        // press and over which no arrow is drawn.
        let covered = (self.features.viewer().open().is_some()
            && matches!(self.features.screen, Screen::Game | Screen::Table))
            || self.guided_start()
            || self.table_frozen()
            || !self.table_shown();
        self.show
            .place_shows(&self.features.screen_cards.placements, moves, covered);
    }

    pub(super) fn prepare_pill(&mut self, view: &PlayerView) {
        self.features.viewer_playback(Playback::Prepare {
            layer: &mut self.layer,
            view,
            profile: self.show.table().profile(),
            words: &self.words,
        });
    }

    pub(super) fn prepare_revealed_pile(&mut self) {
        self.features.viewer_playback(Playback::Resize {
            layer: &mut self.layer,
            profile: self.show.table().profile(),
        });
    }

    /// Advances the opening and viewer after the table has reached this frame.
    pub(super) fn viewing_frame(&mut self, table_now: u64) {
        let visible = self.features.screen == Screen::Game && self.features.sheet.is_none();
        let input = self.step_inputs();
        let turn = self.show.turn_at(table_now);
        let in_game = self.features.screen == Screen::Game;
        self.features.update_steps(steps::Draw {
            layer: &mut self.layer,
            turn,
            input,
            game: in_game,
        });
        if self.features.opening.land(table_now) {
            self.show_screen();
        }
        // A designation's badge moves as the script step that moves the designation begins.
        let sides = self.show.table().layout().regions.len();
        let badges =
            game_hud::hud::badges::held(sides, |side| self.show.designations_at(table_now, side));
        let badges_changed = self.features.shown_badges != badges;
        self.features.shown_badges = badges;
        let focus = self.show.table().layout().pager.map(|pager| pager.focus);
        let focus_changed = self.features.shown_focus != focus;
        self.features.shown_focus = focus;
        if badges_changed || focus_changed {
            self.show_screen();
        }
        let views_shown = self.show.views_shown();
        if views_shown != self.features.opening.views_shown {
            self.features.opening.views_shown = views_shown;
            let played = self.show.shown().map(|update| &update.view);
            let companions = [Side::YOU, Side::OPPONENT]
                .map(|side| played.is_some_and(|view| view.players.at(side).companion.is_some()));
            let companions_changed = self.features.shown_companions != companions;
            self.features.shown_companions = companions;
            let sides = self.show.table().layout().regions.len();
            let plates = game_hud::hud::badges::plates_held(sides, played);
            let plates_changed = self.features.shown_plates != plates;
            self.features.shown_plates = plates;
            if let Some(side) = self.features.companion_inspected
                && played.is_none_or(|view| view.players.at(side).companion.is_none())
            {
                self.features.companion_inspected = None;
            }
            let was_opening = self.features.opening.shown || self.show.table().hand_away();
            // The phone pager's badges show the totals of the view at rest (`players::badge`).
            let paged = self.show.table().layout().pager.is_some();
            if companions_changed
                || plates_changed
                || paged
                || was_opening
                || played.is_some_and(game_hud::screens::opening::in_opening)
            {
                self.show_screen();
            }
        }
        let holds = self.show.lit().open().iter().any(|open| {
            matches!(open.span, Span::Revealed { .. })
                && open.ends.is_none_or(|ends| ends.to > self.now)
        });
        if !holds && self.features.viewer().open() == Some(Viewed::Revealed) {
            self.view(None);
        }
        // Battlefield viewers let the player answer the prompt they were opened under.
        let prompt_ended = || self.prompt_key() != self.features.screen_cards.row_prompt;
        let close = match self.features.viewer().open() {
            Some(Viewed::Row { .. }) => prompt_ended(),
            Some(Viewed::Attached(host)) => {
                prompt_ended()
                    || self
                        .show
                        .latest()
                        .is_none_or(|update| !has_attachments(&update.view, host))
            }
            _ => false,
        };
        if close {
            self.view(None);
        }
        self.features.viewer_playback(Playback::Draw {
            layer: &mut self.layer,
            profile: self.show.table().profile(),
            tuning: self.show.table().data().revealed,
            visible: visible && holds,
        });
    }

    /// Poses the opening coin on the table clock without laying out the screen again.
    pub(super) fn pose_opening_coin(&mut self, now: u64) {
        let report_open = self.bug_open();
        let opening = &mut self.features.opening;
        if let (Some(element), Some((motion, since))) = (opening.coin_element, opening.motion) {
            let diameter = opening::coin::diameter(self.show.table().profile());
            let (offset, scale, moving) = if self.frame.reduced_motion() {
                (Vec2::ZERO, Vec2::ONE, false)
            } else {
                motion.pose(now.saturating_sub(since), diameter)
            };
            self.layer.pose_element(Some(element), offset, scale);
            opening.coin_moving = moving && !report_open;
        } else {
            self.layer.pose_element(None, Vec2::ZERO, Vec2::ONE);
            opening.coin_moving = false;
        }
    }

    pub(super) fn prepare_steps(&mut self) {
        let input = (self.features.screen == Screen::Game).then(|| self.step_inputs());
        self.features.update_steps(steps::Prepare {
            input,
            coming: self.show.coming_turns(),
        });
    }

    pub(super) fn step_inputs(&self) -> game_hud::hud::steps::Inputs {
        game_hud::hud::steps::Inputs::shown(&self.screen_in().hud(), self.features.steps().open)
    }

    /// Whether the open viewer shows the card in `slot` in one of its boxes.
    pub(super) fn viewer_shows(&self, slot: ObjectId) -> bool {
        self.features
            .screen_cards
            .placements
            .iter()
            .any(|shown| shown.object.0 == u32::from(slot.0))
    }

    /// Whether the open prompt lists what it asks about over the table on a shade of its own
    /// (`prompts::covers_table`). The table then takes no press, and the piles' and the rows'
    /// counts, which would stand over its list and its pill, are hidden under the shade, as the
    /// web's `.stage-tray` covers them. The phone's open stops panel covers it too: it lies over
    /// cards, which a press there would reach through it. It is answered for the flat layer
    /// closed while scripts play and open once they have played out (`PromptCover`), except
    /// under the bug report, which keeps the screen as it was.
    pub(super) fn prompt_cover(&self) -> PromptCover {
        let covers = |open: bool| {
            self.seen_cards_mounted()
                || open
                    && ((self.features.prompts.answerable_prompt())
                        .is_some_and(game_hud::prompts::covers_table)
                        || self.step_inputs().in_panel())
        };
        if self.bug_open() {
            let covers = covers(self.table_open());
            return PromptCover {
                playing: covers,
                settled: covers,
                tray: false,
            };
        }
        PromptCover {
            playing: covers(false),
            settled: covers(true),
            tray: (self.features.prompts.answerable_prompt())
                .is_some_and(game_hud::prompts::holds_up),
        }
    }
}

/// Maps a card or count to the pile whose action owns it.
pub(super) fn pointer_pile(
    place: FramePlace,
    screen: Screen,
    no_sheet: bool,
    manual_library: bool,
) -> Option<Viewed> {
    let (side, zone) = match Place::in_frame(place) {
        Some(Place::Card {
            zone,
            side,
            row: None,
        }) => (Some(side), zone),
        Some(Place::SharedPile(zone)) => (None, zone),
        _ => return None,
    };
    let opens = match screen {
        Screen::Game => matches!(
            zone,
            ZoneName::Library | ZoneName::Graveyard | ZoneName::Exile
        ),
        Screen::Table => {
            game_manual::manual::viewers::opens_on_press(zone)
                || (manual_library && zone == ZoneName::Library)
        }
        _ => false,
    };
    (opens && no_sheet).then_some(Viewed::Pile(side, zone))
}
