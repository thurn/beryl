//! Shows the failure notice (`app_screens::failure`). Only `Input::Failure` raises it, so a
//! refused command does not show one by itself.

use super::{Client, SessionCommand};
pub use app_screens::failure::Failure;
use app_screens::failure::{self, Press};
use app_screens::screens::Screen;
use game_table::profiles::Profile;
use kit_base::data::profiles::SlotName;
use kit_base::tokens::space;
use kit_scene::SizeClass;
use kit_ui::element::floats;
use vellum_protocol::protocol::Side;

impl Client {
    /// Shows the notice for `failure` in place of any notice already shown.
    pub(super) fn show_failure(&mut self, failure: Failure) {
        let window = self.layout_window();
        let safe_width =
            (window.size.width - window.safe_area.left - window.safe_area.right).max(0.0);
        self.layer.float(
            floats::FAILURE,
            Some(failure::notice(failure, failure::max_width(safe_width))),
        );
        self.make_room_for_failure();
    }

    /// The height of the band the notice takes above the screen: on a phone while it is shown,
    /// and otherwise none.
    pub(super) fn failure_band(&self) -> f32 {
        let compact = self.window.size_class == Some(SizeClass::Compact);
        (self.layer.float_size(floats::FAILURE))
            .filter(|_| compact)
            .map_or(0.0, |notice| failure::band(notice.y))
    }

    /// Lays the screen out again when the notice's band changed, and puts the notice in place.
    fn make_room_for_failure(&mut self) {
        if self.window.size_class == Some(SizeClass::Compact) {
            self.resize(self.window);
        } else {
            self.place_failure();
        }
    }

    /// Puts the notice at the middle of the screen's top edge, inside the safe area. On short
    /// desktop game screens where the notice would cover the opponent's step stops, places it
    /// centred below the opponent's life orb instead.
    pub(super) fn place_failure(&mut self) {
        let band = self.failure_band();
        let window = self.layout_window();
        let safe_width =
            (window.size.width - window.safe_area.left - window.safe_area.right).max(0.0);
        let mut look = failure::look(
            window.safe_area.left,
            safe_width,
            window.safe_area.top,
            band,
        );
        if band == 0.0
            && self.features.screen == Screen::Game
            && let Some(notice) = self.layer.float_size(floats::FAILURE)
        {
            let profile = Profile::for_window(&self.data().profiles, window);
            if let Some(steps) = game_hud::hud::steps::bounds(Side::Opponent, profile)
                && look.point.y + notice.y > steps.y
                && let Some(orb) = profile.slot(SlotName::PlayerOpponent)
            {
                look.point.y = orb.rect.y + orb.rect.height + space::S;
            }
        }
        self.layer.set_float_look(floats::FAILURE, look);
    }

    /// Carries out a press on the notice. Either press takes the notice away.
    pub(super) fn press_failure(&mut self, press: Press) {
        if press == Press::Resume {
            self.commands.push_back(SessionCommand::Resume);
        }
        self.layer.float(floats::FAILURE, None);
        self.make_room_for_failure();
        self.wake = kit_frame::frame::Wake::Now;
    }
}
