//! The interaction a pointer press has captured (`Control`), and ending it: when the press
//! lifts, when a new press begins, or when the gesture is cancelled.

use super::super::Client;
use super::super::card_input::{Arrange, Hold};
use super::super::carry::Carry;
use super::super::pickup::Pickup;
use kit_frame::frame::ElementId;
use kit_ui::layout::Edit;

/// View state used when a captured interaction changes its presentation.
#[derive(Default)]
pub(in crate::client) enum Control {
    #[default]
    None,
    /// Wait for a horizontal drag or tap before changing the level.
    TouchSlider(ElementId),
    ScrollThumb(kit_ui::layout::ScrollThumb),
    Slider(ElementId),
    Field(ElementId),
    Card(Hold, Option<Arrange>),
    Order(Carry),
    /// A card picked up by Confirm, as the press equivalent of a drag (`super::super::pickup`).
    Held(Pickup),
}

impl Client {
    pub(in crate::client) fn end_control(&mut self) {
        self.routes.held_protection = None;
        self.routes.action = None;
        self.routes.auto_tap = None;
        match std::mem::take(&mut self.routes.control) {
            Control::Order(carry) if carry.lifted => self.put_item_down(),
            Control::Held(pickup) => {
                if pickup.in_row() {
                    self.preview_order(None);
                }
                if pickup.is_table() && self.features.table().landing.is_some() {
                    self.features
                        .update_table(game_manual::features::table::Change::Landing(None));
                    self.show_screen();
                }
                self.release_card_motion(None);
            }
            Control::Card(_, arrange) => {
                if arrange.is_some() && self.show.pointer().held().is_some() {
                    self.preview_order(None);
                }
                self.release_card_motion(None);
            }
            Control::Field(_) => {
                self.edit(Edit::Up);
            }
            _ => {}
        }
    }

    pub(in crate::client) fn suppress_press(&mut self) {
        self.routes.router.suppress_press();
    }

    pub(in crate::client) fn cancel_gesture(&mut self) {
        self.routes.router.cancel();
        self.end_control();
    }

    pub(in crate::client) fn cancel_touch(&mut self) {
        if self.routes.router.cancel_touch() {
            self.cancel_interaction();
        }
    }

    pub(in crate::client) fn cancel_interaction(&mut self) {
        self.routes.scrolling.cancel();
        self.cancel_gesture();
        if self.features.table().sweep.is_some() {
            self.features
                .update_table(game_manual::features::table::Change::Sweep(None));
            self.show_screen();
        }
        self.layer.point_at(None, None);
        self.layer.hover_target(None, None);
    }
}
