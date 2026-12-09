//! Pick-up mode for an item of an order prompt's row (`prompts::order`), the press equivalent
//! of carrying it along the row (`super::carry`). Confirm on a focused item lifts it out of the
//! row into the float a pointer carries it in. Left and right move the float one place along
//! the row, Confirm drops it there with the `Click::Drop` that letting a pointer go there sends,
//! and Cancel puts it back and sends nothing. If the prompt changes while the item is held, it
//! goes back, as it does for a drag that the new prompt no longer has the item for.

use glam::Vec2;
use kit_frame::frame::{ElementId, Wake};
use kit_scene::focus_search::Direction;
use kit_ui::layout::FloatLook;
use vellum_protocol::prompt::Click;

use super::Client;
use super::card_input::drop_slot;
use super::carry::{Carry, Keyed, item_of};
use super::input::Control;
use game_hud::prompts::order;
use kit_ui::element::floats;

impl Client {
    /// The order item picked up by Confirm, if one is held.
    fn keyed_item(&self) -> Option<(Carry, Keyed)> {
        match self.routes.control {
            Control::Order(carry) => carry.keyed.map(|keyed| (carry, keyed)),
            _ => None,
        }
    }

    /// The middle of the place where the order item picked up by Confirm is held, if one is.
    pub(super) fn item_point(&self) -> Option<Vec2> {
        let (_, keyed) = self.keyed_item()?;
        let prompt = self.features.prompts.current()?;
        let cell = order::cell_at(prompt, self.show.table().profile(), keyed.place)?;
        Some(Vec2::new(
            cell.x + cell.width / 2.0,
            cell.y + cell.height / 2.0,
        ))
    }

    /// Confirm on the flat control `id`: picks it up if it is an item of the open order
    /// prompt's row. Returns whether it did.
    pub(super) fn pick_up_item(&mut self, id: ElementId) -> bool {
        if self.features.prompts.waiting_for_reply() {
            return false;
        }
        let Some(on) = self.layer.press_of(id).and_then(item_of) else {
            return false;
        };
        let Some(prompt) = (self.features.prompts.current()).filter(|_| self.features.layer_open)
        else {
            return false;
        };
        let profile = self.show.table().profile();
        let (Some((place, _)), Some(cell), Some(decision)) = (
            order::place_of(prompt, on),
            order::cell_of(prompt, profile, on),
            self.features.prompts.decision(),
        ) else {
            return false;
        };
        let carry = Carry {
            on,
            start: Vec2::new(cell.x, cell.y),
            lifted: false,
            keyed: Some(Keyed {
                place,
                version: (decision, prompt.revision),
            }),
        };
        self.end_control();
        self.lift_item(carry);
        self.place_item(place);
        true
    }

    /// A move action while an order item is picked up: left and right take it one place along
    /// the row, if there is a place that way. Returns whether an item is picked up, so that the
    /// move goes nowhere else.
    pub(super) fn move_item_by_key(&mut self, direction: Direction) -> bool {
        let Some((carry, keyed)) = self.keyed_item() else {
            return false;
        };
        let Some(prompt) = self.features.prompts.current() else {
            return true;
        };
        let profile = self.show.table().profile();
        let cell = |place: usize| order::cell_at(prompt, profile, place);
        let Some(here) = cell(keyed.place) else {
            return true;
        };
        // The row runs from the first to resolve at the right, so which neighbour lies to the
        // left is read from where the cells are drawn.
        let next = [keyed.place.checked_sub(1), keyed.place.checked_add(1)]
            .into_iter()
            .flatten()
            .find(|&place| {
                cell(place).is_some_and(|cell| match direction {
                    Direction::Left => cell.x < here.x,
                    Direction::Right => cell.x > here.x,
                    Direction::Up | Direction::Down => false,
                })
            });
        if let Some(place) = next {
            self.routes.control = Control::Order(Carry {
                keyed: Some(Keyed { place, ..keyed }),
                ..carry
            });
            self.place_item(place);
        }
        true
    }

    /// Confirm while an order item is picked up: drops it at the place it is held, as a
    /// pointer let go there does. Returns whether an item was picked up.
    pub(super) fn set_item_down(&mut self) -> bool {
        let Some((carry, keyed)) = self.keyed_item() else {
            return false;
        };
        self.routes.control = Control::None;
        self.put_item_down();
        let from = (self.features.prompts.current())
            .filter(|_| self.still_ordering(carry))
            .and_then(|prompt| order::place_of(prompt, carry.on))
            .map(|(from, _)| from);
        if let Some(from) = from.filter(|&from| from != keyed.place)
            && let Ok(at) = u16::try_from(drop_slot(from, keyed.place))
        {
            self.click(Click::Drop {
                on: carry.on,
                pile: 0,
                at,
            });
        }
        self.wake = Wake::Now;
        true
    }

    /// Cancel while an order item is picked up: puts it back in the row, sending nothing.
    /// Returns whether an item was picked up.
    pub(super) fn put_item_back(&mut self) -> bool {
        if self.keyed_item().is_none() {
            return false;
        }
        self.end_control();
        self.wake = Wake::Now;
        true
    }

    /// Puts back an order item picked up in a prompt that has since changed.
    pub(super) fn settle_item(&mut self) {
        if let Some((carry, keyed)) = self.keyed_item()
            && (self.prompt_version() != Some(keyed.version) || !self.still_ordering(carry))
        {
            self.put_item_back();
        }
    }

    /// Draws the picked-up item's float over the row's cell at `place`.
    fn place_item(&mut self, place: usize) {
        let Some(cell) = (self.features.prompts.current())
            .and_then(|prompt| order::cell_at(prompt, self.show.table().profile(), place))
        else {
            return;
        };
        self.layer.set_float_look(
            floats::CARRIED_ITEM,
            FloatLook {
                point: Vec2::new(cell.x, cell.y),
                ..FloatLook::default()
            },
        );
        self.wake = Wake::Now;
    }
}
