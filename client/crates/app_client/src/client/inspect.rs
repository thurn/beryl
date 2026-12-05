//! Which card the inspector shows, and showing it (`inspect::inspector`) as the float
//! `floats::INSPECTOR` of the flat layer.
//!
//! The pointer finds the card it is over after each frame is built (`Show::point`), so the
//! inspector follows the card the last frame found. A frame whose hovered card differs from the
//! one the inspector last looked at draws again at once (`Client::frame` sets `Wake::Now`). The float is laid out
//! only when the inspected card, its place or the game changes, so a still frame lays nothing
//! out and allocates nothing.

use beryl_protocol::protocol::{ObjectId, PlayerDesignation, PlayerView, Side};
use game_table::table::Table;
use glam::Vec2;

use super::Client;
use app_screens::screens::Screen;
use game_hud::hud::inspector;

impl Client {
    /// Whether a script plays faster while many updates wait to play (`Show::set_catch_up`).
    /// The match tools turn this off, since the web interface never catches up.
    pub fn set_catch_up(&mut self, catch_up: bool) {
        self.show.set_catch_up(catch_up);
    }
}

impl Client {
    /// Shows the inspector for the card the last frame found under the pointer, or none, and
    /// lays it out again if the card, its place, or the view or prompt (`Inspector::due`) changed
    /// since it was last laid out. It asks for the card's face at full size. It also shows the
    /// word a refused click puts under a permanent, at the table's time `now`.
    pub(super) fn inspect(&mut self, now: u64) {
        let until = self.refusal_frame(now);
        // The bug report freezes the table with the card the player was reading still shown,
        // so that its picture holds it: the pointer then moves over the report, not the table.
        let hovered = if self.bug_open() {
            self.features.bug_inspected
        } else {
            self.hovered_slot()
        };
        let visible = matches!(self.features.screen, Screen::Game | Screen::Table)
            && (self.features.sheet.is_none() || self.bug_open())
            && !(self.features.game_log_open()
                && self.show.table().profile().size_class()
                    == kit_base::data::profiles::SizeClass::Compact);
        let decision = self.open_decision().map(|decision| decision.id);
        let view = self
            .show
            .latest()
            .map(|update| &update.view)
            .filter(|_| visible);
        let protected_player = if self.hud_shown() && self.features.viewer().open().is_none() {
            let shown = self.show.shown().map(|update| &update.view);
            let table = self.show.table();
            self.routes
                .held_protection
                .filter(|&side| has_protection(shown, side))
                .or_else(|| protected_orb_at(shown, table, self.table_mouse()?))
                .filter(|_| visible && !self.features.opening.shown && !self.at_table())
        } else {
            None
        };
        let faces = self.features.draw_inspector(inspector::Draw {
            layer: &mut self.layer,
            frame: &self.frame,
            faces: self.show.faces().list(),
            profile: self.show.table().profile(),
            view,
            prompt: None,
            decision,
            hovered,
            protected_player,
            until,
            words: &self.words,
        });
        for face in faces.into_iter().flatten() {
            self.show.faces_mut().want_full(face);
        }
    }

    /// The slot of the card the last frame found under the pointer, whether or not the
    /// inspector reads it.
    pub(super) fn hovered_slot(&self) -> Option<ObjectId> {
        let slot = self.show.pointer().hovered()?;
        u16::try_from(slot).ok().map(ObjectId)
    }
}

/// The protected life orb at a pointer position. The hit area follows the same
/// layout anchor as the total, with a minimum 40-point area for a resting finger.
pub(super) fn protected_orb_at(view: Option<&PlayerView>, table: &Table, at: Vec2) -> Option<Side> {
    use game_hud::art::orb;
    let units = table.layout().play.life.orb_scale;
    let half = (orb::MARK_HALF * units).max(Vec2::splat(20.0));
    [Side::You, Side::Opponent].into_iter().find(|&side| {
        let centre = table.life_centre(side) + Vec2::Y * orb::face_offset(side) * units;
        has_protection(view, side) && (at - centre).abs().cmple(half).all()
    })
}

fn has_protection(view: Option<&PlayerView>, side: Side) -> bool {
    view.is_some_and(|view| {
        view.players
            .at(side)
            .designations
            .contains(&PlayerDesignation::ProtectionFromEverything)
    })
}
