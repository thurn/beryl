//! Pick-up mode, the press equivalent of carrying a card into a pile of a split prompt (a scry's
//! top and bottom, a hand and a library), which a pointer can only do by dragging.
//!
//! Confirm on a card that the player may carry between the prompt's piles (`Client::holdable`)
//! picks it up, and it lifts as a dragged card does (`Show::carry_card`). While it is held, the
//! move actions go only among the places where it can be dropped, one at the end of each pile
//! that is not closed, and the card follows the place it is at, which is also where the readers
//! of hover look (`Client::pointer_position`). Confirm lets it go there through the code that a
//! pointer release uses (`Client::drop_held`), and Cancel puts it back. If the prompt changes
//! while a card is held, the card goes back, as it does for a drag.
//!
//! The cards of an order tray, a prompt with one pile in which the player puts cards in order,
//! as for the top or bottom of a library (`Client::order_version`), are reordered rather than
//! carried. Confirm picks one up, left and right move it one place along the row while its
//! neighbours make room with the sort motion a drag shows (`Client::preview_order`), and
//! Confirm sets it there with the `Click::Drop` that a drag let go there sends
//! (`Client::drop_in_order`). Order prompts' items are picked up in `super::item_pickup`.
//!
//! Two drags are left to Confirm's click. A hand card that a drag would carry above the fan is
//! played by Confirm as a click on it. A card on the manual table keeps Confirm's click, which
//! taps, plays or resolves it; the manual table's own commands move cards between zones.

use app_screens::screens::Screen;
use beryl_protocol::DecisionId;
use beryl_protocol::prompt::ShapeBody;
use game_hud::prompts;
use glam::Vec2;
use kit_frame::frame::Wake;
use kit_scene::focus_search::Direction;
use kit_scene::input::Target;

use super::Client;
use super::input::{Control, Node};

/// A card picked up by Confirm.
#[derive(Clone, Copy)]
pub(super) struct Pickup {
    slot: usize,
    /// The decision and revision of the prompt it was picked up in.
    version: (DecisionId, u32),
    /// The place where it is held: where a pointer carrying it would be.
    at: Vec2,
    /// The box of the tray it is over, from which a move goes to another.
    over: usize,
    /// For a card of an order tray, its place in the row and the place it has been moved to,
    /// each counted from the first.
    row: Option<(usize, usize)>,
}

impl Pickup {
    /// Whether the card is being reordered within an order tray's row.
    pub(super) fn in_row(&self) -> bool {
        self.row.is_some()
    }
}

impl Client {
    /// The card picked up by Confirm, if one is held.
    fn pickup(&self) -> Option<Pickup> {
        match self.routes.control {
            Control::Held(pickup) => Some(pickup),
            _ => None,
        }
    }

    /// Where the card picked up by Confirm is held, if one is.
    pub(super) fn pickup_point(&self) -> Option<Vec2> {
        (self.pickup().map(|pickup| pickup.at)).or_else(|| self.item_point())
    }

    /// The open prompt's decision and revision.
    pub(super) fn prompt_version(&self) -> Option<(DecisionId, u32)> {
        let prompt = self.features.prompts.answerable_prompt()?;
        Some((self.features.prompts.decision()?, prompt.revision))
    }

    /// Confirm on the table object whose press point is `at`: picks it up if it is a card the
    /// open prompt lets the player carry between its piles. Returns whether it did.
    pub(super) fn pick_up(&mut self, at: Vec2) -> bool {
        if self.features.screen != Screen::Game
            || self.features.sheet.is_some()
            || self.features.prompts.waiting_for_reply()
        {
            return false;
        }
        let (target, _, _) = self.pointer_scene().pick(at, None, None);
        let Some(Target {
            node: Node::Card(slot),
            container: Some(place),
        }) = target
        else {
            return false;
        };
        if !self.show.table().in_tray(slot) || !self.holdable(slot, place) {
            return false;
        }
        let row = (self.arrange_from(slot)).map(|arrange| (arrange.from, arrange.from));
        if row.is_none() && self.order_version().is_some() {
            return false;
        }
        let (Some(version), Some(over)) = (
            self.prompt_version(),
            self.show.table().tray_grid_index(slot),
        ) else {
            return false;
        };
        self.end_control();
        self.routes.control = Control::Held(Pickup {
            slot,
            version,
            at,
            over,
            row,
        });
        self.carry_to(slot, at);
        true
    }

    /// A move action while a card is picked up: the card goes to the nearest place in
    /// `direction` where it can be dropped in another box, or stays where it is if there is
    /// none. Returns whether a card
    /// is picked up, so that the move goes nowhere else.
    pub(super) fn move_held(&mut self, direction: Direction) -> bool {
        let Some(mut pickup) = self.pickup() else {
            return self.move_item_by_key(direction);
        };
        if let Some((from, to)) = pickup.row {
            let next = match direction {
                Direction::Left => to.checked_sub(1),
                Direction::Right => to.checked_add(1),
                Direction::Up | Direction::Down => None,
            };
            if let Some((to, at)) =
                next.and_then(|to| Some((to, self.show.table().tray_order_point(to)?)))
            {
                pickup.row = Some((from, to));
                pickup.at = at;
                self.routes.control = Control::Held(pickup);
                self.carry_to(pickup.slot, at);
                self.preview_order(Some((from, to)));
            }
            return true;
        }
        let unit = match direction {
            Direction::Up => Vec2::NEG_Y,
            Direction::Down => Vec2::Y,
            Direction::Left => Vec2::NEG_X,
            Direction::Right => Vec2::X,
        };
        // The nearest place ahead, counting a step to the side as twice one straight ahead.
        let next = (self.drop_places().into_iter())
            .filter(|&(over, _)| over != pickup.over)
            .filter_map(|(over, place)| {
                let offset = place - pickup.at;
                let along = offset.dot(unit);
                (along > 1.0).then(|| (along + 2.0 * (offset - unit * along).length(), over, place))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, over, place)) = next {
            pickup.at = place;
            pickup.over = over;
            self.routes.control = Control::Held(pickup);
            self.carry_to(pickup.slot, place);
        }
        true
    }

    /// Confirm while a card is picked up: lets it go where it is held, as a pointer let go
    /// there does. Returns whether a card was picked up.
    pub(super) fn put_down(&mut self) -> bool {
        let Some(pickup) = self.pickup() else {
            return self.set_item_down();
        };
        self.routes.control = Control::None;
        self.release_card_motion(Some(pickup.at));
        if let Some((from, to)) = pickup.row {
            self.drop_in_order(pickup.slot, from, to);
        } else {
            self.drop_held(pickup.slot, pickup.at);
        }
        self.wake = Wake::Now;
        true
    }

    /// Cancel while a card is picked up: puts it back where it lay, sending nothing. Returns
    /// whether a card was picked up.
    pub(super) fn put_back(&mut self) -> bool {
        if self.pickup().is_none() {
            return self.put_item_back();
        }
        self.end_control();
        self.wake = Wake::Now;
        true
    }

    /// Puts back a card or order item picked up in a prompt that has since changed, before a
    /// frame is drawn.
    pub(super) fn settle_pickup(&mut self) {
        if let Some(pickup) = self.pickup()
            && self.prompt_version() != Some(pickup.version)
        {
            self.put_back();
        }
        self.settle_item();
    }

    /// Draws the card in `slot` carried at `at`, as a drag does on each move. A drag within an
    /// order tray's row leaves the prompt's view alone, and so does this.
    fn carry_to(&mut self, slot: usize, at: Vec2) {
        let table_now = self.features.bug().table_time(self.now);
        self.show.carry_card(slot, at, table_now);
        self.routes.scrolling.cancel();
        self.layer.point_at(None, None);
        if !self.pickup().is_some_and(|pickup| pickup.in_row()) {
            self.sync_prompt_carry();
        }
        self.wake = Wake::Now;
    }

    /// The places where a picked-up card can be dropped: the end of each pile of the open split
    /// that is not closed, each with the index of its box.
    fn drop_places(&self) -> Vec<(usize, Vec2)> {
        let Some(prompt) = self.features.prompts.answerable_prompt() else {
            return Vec::new();
        };
        let (ShapeBody::Split { piles }, Some(shown)) = (&prompt.body, prompts::Piles::of(prompt))
        else {
            return Vec::new();
        };
        let table = self.show.table();
        (shown.pile_indices().iter().enumerate())
            .filter(|&(_, &pile)| piles.get(pile).is_some_and(|pile| !pile.closed))
            .filter_map(|(over, _)| Some((over, table.tray_drop_point(over)?)))
            .collect()
    }
}
