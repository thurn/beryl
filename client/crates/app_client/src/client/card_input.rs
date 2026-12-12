//! Routes prompt clicks and delivers released table cards to the manual table, prompt or inspector.

use glam::Vec2;
use vellum_protocol::prompt::{ButtonId, Click, Purpose, ShapeBody};
use vellum_protocol::protocol::{Candidate, CandidateIndex, DecisionId, ObjectId, Side, ZoneName};
use vellum_protocol::script::{OwnStep, Subject};

use super::{
    Client, SessionCommand,
    input::{Control, Node, ScenePoint},
};
use app_screens::screens::Screen;
use game_hud::hud::inspector::Message as Inspect;
use game_hud::prompts;
use game_manual::features::table::Change;
use game_play::pointer::rows::scroller_of;
use game_table::table::Place;
use game_table::table::Scroller;
use kit_base::pose::Curve;
use kit_frame::frame::Place as FramePlace;
use kit_scene::input::{Direction, Target};
use kit_ui::element::Action;
use kit_ui::input::{Button, PointerKind, PointerPhase};

#[derive(Clone, Copy)]
pub(super) enum Hold {
    Never,
    Drag,
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy)]
pub(super) struct Arrange {
    pub(super) version: (DecisionId, u32),
    /// The card's place in the row, from the first.
    pub(super) from: usize,
}

/// The `at` of a `Click::Drop` that moves an item from place `from` of a row to place `to`.
/// The protocol counts slots before taking the moving item out of the row, so a move to a
/// later place is a drop before the item after it.
pub(super) fn drop_slot(from: usize, to: usize) -> usize {
    to + usize::from(to > from)
}

impl Client {
    /// Clicks the open prompt, naming the decision and the prompt's state the click was made
    /// on. Does nothing while no prompt is open.
    pub(super) fn click(&mut self, click: Click) {
        if self.features.prompts.browser_hidden() {
            return;
        }
        match (self.features.prompts).combo_click(click, self.views, &self.show) {
            Some(prompts::router::Counted::Run(request)) => {
                self.commands.push_back(SessionCommand::Combo(request));
                return;
            }
            Some(prompts::router::Counted::Kept) => return,
            None => {}
        }
        if matches!(
            click,
            Click::Button {
                button: ButtonId::Cancel
            }
        ) {
            if let Some(decision) = self.features.prompts.cancel() {
                self.commands.push_back(SessionCommand::Cancel(decision));
            }
            return;
        }
        if let Some(request) = self.features.prompts.click(click, &mut self.show) {
            self.commands.push_back(SessionCommand::Click(request));
        }
    }

    /// Answers an unheld (`ShapeBody::Candidates`) decision with the chosen candidate.
    pub(super) fn choose(&mut self, index: CandidateIndex) {
        if self.features.prompts.browser_hidden() {
            return;
        }
        if let Some(request) = self.features.prompts.choose(index) {
            self.commands.push_back(SessionCommand::Choose(request));
        }
    }

    /// Gives the captured card every move after pickup, wherever the pointer goes.
    pub(super) fn held_card_point(&mut self, point: &ScenePoint) -> bool {
        let Control::Card(hold, arrange) = self.routes.control else {
            return false;
        };
        if !point.captured {
            return false;
        }
        if let Some(arrange) = arrange
            && self.order_version() != Some(arrange.version)
        {
            self.cancel_gesture();
            return true;
        }
        let pointer = point.pointer;
        if let Some(drag) = point.drag
            && let Some(Target {
                node: Node::Card(slot),
                ..
            }) = drag.source
            && (self.show.pointer().held() == Some(slot)
                || (drag.pickup_ready
                    && match hold {
                        Hold::Never => false,
                        Hold::Drag => true,
                        Hold::Vertical => drag.direction == Direction::Vertical,
                        Hold::Horizontal => drag.direction == Direction::Horizontal,
                    }))
        {
            if arrange.is_some() && self.features.prompts.waiting_for_reply() {
                self.cancel_gesture();
                return true;
            }
            let table_now = self.features.bug().table_time(self.now);
            self.show.carry_card(slot, pointer.position, table_now);
            self.routes.scrolling.cancel();
            self.layer.point_at(None, None);
            if let Some(arrange) = arrange {
                self.arrange_card(point, slot, arrange);
            } else if pointer.phase == PointerPhase::Move {
                if self.features.screen == Screen::Table {
                    self.follow_landing(point);
                }
                self.sync_prompt_carry();
            } else {
                self.release_card_motion(Some(pointer.position));
                if !point.on_screen() {
                    self.drop_card(slot, point);
                }
            }
            return true;
        }
        false
    }

    pub(super) fn order_version(&self) -> Option<(DecisionId, u32)> {
        let prompt = self.features.prompts.answerable_prompt()?;
        prompts::ordered_cards(prompt)?;
        Some((self.features.prompts.decision()?, prompt.revision))
    }

    pub(super) fn arrange_from(&self, slot: usize) -> Option<Arrange> {
        let cards = prompts::ordered_cards(self.features.prompts.answerable_prompt()?)?;
        let from = cards.iter().position(|card| usize::from(card.0) == slot)?;
        Some(Arrange {
            version: self.order_version()?,
            from,
        })
    }

    fn arrange_card(&mut self, point: &ScenePoint, slot: usize, arrange: Arrange) {
        let pointer = point.pointer;
        let target = (!point.on_screen())
            .then(|| self.show.table().tray_order_slot(pointer.position))
            .flatten();
        self.preview_order(target.map(|to| (arrange.from, to)));
        if pointer.phase != PointerPhase::Up {
            return;
        }
        self.routes.control = Control::None;
        self.release_card_motion(Some(pointer.position));
        if let Some(to) = target {
            self.drop_in_order(slot, arrange.from, to);
        }
    }

    /// Sends the drop that moves the card in `slot` from place `from` of the order tray's row
    /// to place `to`, or nothing when the two are the same.
    pub(super) fn drop_in_order(&mut self, slot: usize, from: usize, to: usize) {
        if let Ok(slot) = u16::try_from(slot)
            && let Ok(at) = u16::try_from(drop_slot(from, to))
            && to != from
        {
            self.click(Click::Drop {
                on: Subject::Object {
                    slot: ObjectId(slot),
                },
                pile: 1,
                at,
            });
        }
    }

    /// Uses the tray's existing sort motion whenever the drag crosses into another slot.
    pub(super) fn preview_order(&mut self, moving: Option<(usize, usize)>) {
        let sort = OwnStep::TrayLifts { sorted: true };
        let (length, curve) = self
            .step_timings
            .entries
            .iter()
            .find(|entry| entry.step == sort)
            .map_or((0, Curve::EASE_OUT), |entry| {
                (
                    (entry.timing.duration * 1_000_000.0) as u64,
                    game_play::named_curve(entry.timing.curve),
                )
            });
        let now = self.features.bug().table_time(self.now);
        self.show
            .preview_tray_order(moving, (now, now.saturating_add(length)), curve);
    }

    pub(super) fn release_card_motion(&mut self, at: Option<Vec2>) {
        self.show.release_card(at);
        self.sync_prompt_carry();
        if self.features.table().landing.is_some() {
            self.features.update_table(Change::Landing(None));
            self.show_screen();
        }
    }

    pub(super) fn sync_prompt_carry(&mut self) {
        self.features
            .prompts
            .carry(self.show.pointer().held(), self.views, &self.show);
    }

    pub(super) fn card_point(&mut self, point: &ScenePoint) {
        let pointer = point.pointer;
        if pointer.phase == PointerPhase::Down
            && pointer.button == Button::Primary
            && let Some(Target {
                node: Node::Card(slot),
                container: Some(place),
            }) = point.target
        {
            let table = self.show.table();
            let in_tray = table.in_tray(slot);
            let hand_scrolls = !in_tray
                && scroller_of(place) == Some(Scroller::Hand)
                && table.row_window(Scroller::Hand).scrolls();
            let tray = if in_tray && pointer.kind == PointerKind::Touch {
                table
                    .tray_grid_index(slot)
                    .and_then(|index| table.tray_viewport(index))
            } else {
                None
            };
            let hold = match (self.holdable(slot, place), tray) {
                (false, _) => Hold::Never,
                // A swipe along the tray scrolls it. A drag across that axis picks up a card.
                (true, Some(viewport)) if viewport.axes().x > 0.0 => Hold::Vertical,
                (true, Some(_)) => Hold::Horizontal,
                (true, None) if hand_scrolls => Hold::Vertical,
                (true, None) => Hold::Drag,
            };
            let arrange = in_tray.then(|| self.arrange_from(slot)).flatten();
            self.routes.control = Control::Card(hold, arrange);
            if self.features.screen == Screen::Table {
                self.routes.auto_tap = self.table_payment(slot).cloned();
            }
        } else if matches!(self.routes.control, Control::Card(_, None))
            && point.drag.is_none()
            && let Some(Target {
                node: Node::Card(slot),
                ..
            }) = point.released_by(|target| target.node)
        {
            if pointer.kind == PointerKind::Touch {
                self.card_tapped(slot);
            } else {
                self.card_clicked(slot);
            }
        }
    }

    pub(super) fn pile_point(&mut self, point: &ScenePoint) {
        if let Some(Target {
            node: Node::Pile(pile),
            ..
        }) = point.released_by(|target| target.node)
            && !self.table_library_clicked(pile)
        {
            self.dispatch(&Action::new(game_hud::hud::viewer::Message::Open(pile)));
        }
    }

    fn drop_card(&mut self, slot: usize, point: &ScenePoint) {
        let at = point.pointer.position;
        let table = self.show.table();
        if self.features.screen == Screen::Table {
            self.table_drop(slot, point);
        } else if table.in_tray(slot) {
            self.drop_held(slot, at);
        } else if let Some(rest) = self.show.pose(slot, self.now) {
            // The game accepts a carried hand card on the table above the fan even when
            // it lands on bare felt.
            let (corners, _) = table.camera().card_box(&rest);
            let top = corners
                .iter()
                .map(|corner| corner.y)
                .fold(f32::INFINITY, f32::min);
            if at.y < top {
                self.card_clicked(slot);
            }
        }
    }

    /// A press that picked nothing up on the card in `slot`: with Cmd held on the
    /// manual table it adds the card to the selection or takes it out, on a card the open
    /// decision refuses it says why (`refuse_click`), and otherwise it clicks the open prompt on
    /// the card.
    pub(super) fn card_clicked(&mut self, slot: usize) {
        if let Ok(slot) = u16::try_from(slot)
            && !self.table_click(ObjectId(slot))
            && !self.refuse_click(ObjectId(slot))
        {
            let on = Subject::Object {
                slot: ObjectId(slot),
            };
            self.click(vellum_protocol::prompt::Click::On { on });
        }
    }

    /// A finger's tap on the card in `slot`: a click if the open prompt can use the card or the
    /// manual table is shown, the refusal if the open decision refuses it, and otherwise the
    /// card shown whole.
    pub(super) fn card_tapped(&mut self, slot: usize) {
        if self.features.screen != Screen::Game || self.usable(slot) {
            self.card_clicked(slot);
        } else if let Ok(slot) = u16::try_from(slot)
            && !self.refuse_click(ObjectId(slot))
        {
            self.features.inspect(&Inspect::Pin(Some(ObjectId(slot))));
        }
    }

    /// Whether a tap on this card should go to the open prompt.
    fn usable(&self, slot: usize) -> bool {
        let Some(prompt) = self
            .features
            .prompts
            .answerable_prompt()
            .filter(|_| self.features.layer_open)
        else {
            return false;
        };
        let Ok(slot) = u16::try_from(slot) else {
            return false;
        };
        let slot = ObjectId(slot);
        let on = Subject::Object { slot };
        prompt.marks.iter().any(|marked| marked.on == on)
            || prompt.unmarked_clicks.contains(&slot)
            // Older recordings only describe unmarked mana sources in the decision.
            || (prompt.is(Purpose::Priority)
                && prompt.unmarked_clicks.is_empty()
                && self.open_decision().is_some_and(|decision| {
                    decision.candidates.iter().any(|candidate| {
                        matches!(candidate.option, Candidate::Mana { slot: source, .. } if source == slot)
                    })
                }))
    }

    /// Whether a press may pick up the card in `slot`, resting at `place`: a card the open
    /// prompt marks, once the prompt is drawn, in the viewer's hand or held up in a tray of two
    /// piles. This is the web interface's `#lifts` in `ui/src/stage/prompt.ts`.
    pub(super) fn holdable(&self, slot: usize, place: FramePlace) -> bool {
        if let Some(holdable) = self.table_holdable(slot, place) {
            return holdable;
        }
        let Some(prompt) = self
            .features
            .prompts
            .answerable_prompt()
            .filter(|_| self.features.layer_open)
        else {
            return false;
        };
        let in_hand = matches!(
            Place::in_frame(place),
            Some(Place::Card {
                zone: ZoneName::Hand,
                side: Side::YOU,
                ..
            })
        );
        let on = u16::try_from(slot).map(|slot| Subject::Object {
            slot: ObjectId(slot),
        });
        // A card in a tray of piles is carried within or between piles, as the web's `#piled` has it.
        // A fan has no pile boxes to drop into; clicking a card moves it between the piles.
        let piled = (self.show.table().held()).is_some_and(|held| {
            !matches!(held.kind, game_table::table::TrayKind::Fan { .. })
                && (held.piles.len() > 1
                    || matches!(held.kind, game_table::table::TrayKind::SingleBox))
        }) && self.show.table().in_tray(slot);
        (in_hand || piled) && (prompt.marks.iter()).any(|marked| Ok(marked.on) == on)
    }

    /// The card in `slot`, held up in the open prompt's tray of piles, was let go at `at`: if it
    /// lands in a pile that is not closed, the prompt is told it was dropped there, before the
    /// card it landed in front of (`Table::tray_landing`), as the web's `#dropped` does. Let go
    /// outside every box, or in a closed pile, it goes back where it lay and nothing is sent.
    pub(super) fn drop_held(&mut self, slot: usize, at: Vec2) {
        let Some(prompt) = self
            .features
            .prompts
            .answerable_prompt()
            .filter(|_| self.features.layer_open)
        else {
            return;
        };
        let (ShapeBody::Split { piles }, Some(shown)) = (&prompt.body, prompts::Piles::of(prompt))
        else {
            return;
        };
        let table = self.show.table();
        let held = shown.held(table.held());
        let Ok(card) = u16::try_from(slot) else {
            return;
        };
        let landed = table.tray_landing(&held, at, ObjectId(card));
        let Some((box_index, before)) = landed else {
            return;
        };
        let Some(&pile) = shown.pile_indices().get(box_index) else {
            return;
        };
        if piles.get(pile).is_none_or(|pile| pile.closed) {
            return;
        }
        if let (Ok(slot), Ok(pile), Ok(before)) = (
            u16::try_from(slot),
            u8::try_from(pile),
            u16::try_from(before),
        ) {
            let on = Subject::Object {
                slot: ObjectId(slot),
            };
            self.click(Click::Drop {
                on,
                pile,
                at: before,
            });
        }
    }
}
