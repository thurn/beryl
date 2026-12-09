//! Carrying a waiting trigger along an order prompt's row (`prompts::order`), as the web
//! interface's `OrderRow` (`ui/src/stage/Tray.tsx`) does: the primary pointer goes down on an
//! item, and once it has travelled the drag threshold the item leaves the row and a float draws
//! it under the pointer, moved by the pointer alone, so that a carry allocates nothing after it
//! begins. Let go, the item is dropped before the item it lands in front of. A press that never
//! travelled the threshold is a click, which the flat layer presses as usual.

use glam::Vec2;
use vellum_protocol::DecisionId;
use vellum_protocol::prompt::{Click, ShapeBody};
use vellum_protocol::script::Subject;

use super::Client;
use super::input::{Control, ScenePoint};
use game_hud::prompts::order;
use kit_ui::element::{Action, floats};
use kit_ui::input::{Button, PointerPhase};
use kit_ui::layout::FloatLook;

/// An item of an order's row that the primary pointer went down on: which item, where the
/// press began, and whether it has travelled the drag threshold and left the row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Carry {
    pub(super) on: Subject,
    pub(super) start: Vec2,
    pub(super) lifted: bool,
    /// Where Confirm's pick-up has moved the item, when keys carry it rather than a pointer
    /// (`super::item_pickup`).
    pub(super) keyed: Option<Keyed>,
}

/// An order item picked up by Confirm: the place in the row, counted from the first to
/// resolve, that the move keys have taken it to, and the decision and revision of the prompt
/// it was picked up in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Keyed {
    pub(super) place: usize,
    pub(super) version: (DecisionId, u32),
}

impl Client {
    pub(super) fn carried_item(&self) -> Option<Subject> {
        match self.routes.control {
            Control::Order(carry) => Some(carry.on),
            _ => None,
        }
    }

    /// Carries an item of the open order prompt's row by `pointer`, as the module describes.
    /// Returns whether the pointer carried an item, and so means nothing else.
    pub(super) fn carry_item(&mut self, point: &ScenePoint) -> bool {
        let pointer = &point.pointer;
        if !point.captured {
            return false;
        }
        match pointer.phase {
            PointerPhase::Down if pointer.button == Button::Primary => {
                if let Some(on) = self.order_item(point) {
                    let carry = Carry {
                        on,
                        start: pointer.position,
                        lifted: false,
                        keyed: None,
                    };
                    self.routes.control = Control::Order(carry);
                }
                false
            }
            PointerPhase::Move => {
                let Control::Order(carry) = self.routes.control else {
                    return false;
                };
                if !self.still_ordering(carry) {
                    self.cancel_gesture();
                    return false;
                }
                if !carry.lifted && point.drag.is_none() {
                    return false;
                }
                if !carry.lifted {
                    self.lift_item(carry);
                }
                self.move_item(carry, pointer.position);
                true
            }
            PointerPhase::Up if pointer.button == Button::Primary => {
                let Control::Order(carry) = self.routes.control else {
                    return false;
                };
                if !carry.lifted {
                    return false;
                }
                self.routes.control = Control::None;
                self.put_item_down();
                if !self.still_ordering(carry) {
                    return true;
                }
                let at = (self.features.prompts.current())
                    .and_then(|prompt| {
                        order::slot_at(prompt, self.show.table().profile(), pointer.position.x)
                    })
                    .and_then(|at| u16::try_from(at).ok());
                if let Some(at) = at {
                    self.click(Click::Drop {
                        on: carry.on,
                        pile: 0,
                        at,
                    });
                }
                true
            }
            _ => false,
        }
    }

    /// Whether the item `carry` names is still in the row of the order prompt open now, which
    /// takes presses. A reply or a view that arrives while the item is carried may replace the
    /// prompt; a drop is then not sent, as the web's `OrderRow` takes no carry while a move is
    /// being sent, and the prompt the session opens next is the one to answer.
    pub(super) fn still_ordering(&self, carry: Carry) -> bool {
        (self.features.prompts.current())
            .filter(|_| self.features.layer_open)
            .is_some_and(|prompt| {
                order::cell_of(prompt, self.show.table().profile(), carry.on).is_some()
            })
    }

    /// The order item whose screen element received this pointer.
    fn order_item(&self, point: &ScenePoint) -> Option<Subject> {
        let prompt = self
            .features
            .prompts
            .current()
            .filter(|_| self.features.layer_open)?;
        if !matches!(prompt.body, ShapeBody::Order { .. }) {
            return None;
        }
        item_of(point.action()?)
    }

    /// Shows the cards Auto Pay would tap while its button is under the pointer.
    pub(super) fn suggest_payment(&mut self, point: Option<&ScenePoint>) {
        let suggesting = match (
            self.features.prompts.current(),
            self.press_at_pointer(point),
        ) {
            (Some(prompt), Some(action)) => {
                matches!(action.downcast_ref(), Some(game_hud::prompts::bar::Message::Button(button))
                    if game_hud::prompts::shows(prompt, *button))
            }
            _ => false,
        };
        self.features
            .prompts
            .suggest(suggesting, self.views, &self.show);
    }

    /// Takes the item `carry` names out of the row and shows it as the carried float, which
    /// stops the press under it from clicking it.
    pub(super) fn lift_item(&mut self, carry: Carry) {
        self.routes.control = Control::Order(Carry {
            lifted: true,
            ..carry
        });
        let float = (self.features.prompts.current()).and_then(|prompt| {
            let view = self.show.latest().map(|update| &update.view);
            let faces = Some(self.show.faces().list());
            let profile = self.show.table().profile();
            order::carried_item(prompt, carry.on, view, faces, profile, &self.words)
        });
        self.layer.float(floats::CARRIED_ITEM, float);
        self.show_screen();
    }

    /// Moves the carried float so that the item keeps the place under the pointer, now at
    /// `at`, that it had where the press began.
    fn move_item(&mut self, carry: Carry, at: Vec2) {
        let Some(cell) = (self.features.prompts.current())
            .and_then(|prompt| order::cell_of(prompt, self.show.table().profile(), carry.on))
        else {
            return;
        };
        self.layer.set_float_look(
            floats::CARRIED_ITEM,
            FloatLook {
                point: Vec2::new(cell.x, cell.y) + (at - carry.start),
                ..FloatLook::default()
            },
        );
    }

    /// Takes the carried float away and puts its item back in the row, until the session's
    /// reply to the drop draws the row again.
    pub(super) fn put_item_down(&mut self) {
        self.layer.float(floats::CARRIED_ITEM, None);
        self.show_screen();
    }
}

/// The order item that a press on `action` would put first, if `action` is an order item's.
pub(super) fn item_of(action: &Action) -> Option<Subject> {
    match order::click(action)? {
        Click::Drop {
            on: on @ Subject::Ability { .. },
            ..
        } => Some(*on),
        _ => None,
    }
}
