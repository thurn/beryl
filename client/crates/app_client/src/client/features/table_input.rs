//! The manual table's pointer, on the client's side: picking up a card and dropping it
//! (`manual::drop`), Cmd-clicking a card and sweeping a rectangle to select (`manual::selection`),
//! clicking what a command acts toward (`manual::arrows`), and the marks and arrow these draw on
//! each frame.

use game_hud::inspect::Viewed;
use vellum_protocol::protocol::{ObjectId, Side, TableObjectRef, ZoneName};
use vellum_protocol::script::{Mark, Subject};

use super::super::{
    Client, Platform,
    input::{Node, ScenePoint, SceneTarget},
};

use app_screens::screens::Screen;
use game_manual::features::table::Change;
use game_manual::manual::arrows::{self, Pick};
use game_manual::manual::drop::{self, Area, End};
use game_manual::manual::selection;
use game_manual::manual::{Target, target_from_hit};
use game_play::light::{MarkSpan, Span};
use game_play::verbs::Interval;
use game_table::table::{DropZone, Place};
use glam::Vec2;
use kit_base::geometry::Rect;
use kit_frame::frame::{Place as FramePlace, Role, StateBits};
use kit_ui::input::{Button, PointerPhase};

impl Client {
    /// Whether the manual table is shown with nothing over it that takes the pointer: the table
    /// screen, a table's view, no sheet, menu or overlay.
    pub(in crate::client) fn at_table(&self) -> bool {
        self.features.screen == Screen::Table
            && self.features.sheet.is_none()
            && self.features.menu().is_none()
            && !self.features.overlay_open()
            && (self.show.latest()).is_some_and(|update| update.view.table.is_some())
    }

    /// Takes `pointer` on the manual table before anything else does, as the module describes.
    /// Returns whether it meant something here, and so nothing else.
    pub(in crate::client) fn manual_point(&mut self, point: &ScenePoint) -> bool {
        let pointer = &point.pointer;
        if self.features.screen != Screen::Table {
            return false;
        }
        if pointer.phase == PointerPhase::Down {
            self.features
                .update_table(Change::Shift(pointer.modifiers.shift));
            // Cmd is Control off the Mac, as the web's `meta` click is.
            let meta = if self.platform == Platform::Mac {
                pointer.modifiers.command
            } else {
                pointer.modifiers.control
            };
            self.features.update_table(Change::Meta(meta));
        }
        if self.features.table().picking.is_some() {
            return self.pick_target(point);
        }
        if self.life_clicked(point) {
            return true;
        }
        if self.sweep(point) {
            return true;
        }
        false
    }

    /// While a command waits for its target, a press on a card or a life total gives it that
    /// target, and a press anywhere else gives up. Every press then means nothing else.
    fn pick_target(&mut self, point: &ScenePoint) -> bool {
        let pointer = &point.pointer;
        if pointer.phase != PointerPhase::Down {
            return matches!(pointer.phase, PointerPhase::Up);
        }
        let Some(pick) = self.features.table().picking else {
            return false;
        };
        self.features.update_table(Change::Pick(None));
        let clicked = self.manual_pointer_target(point);
        if pointer.button == Button::Primary
            && let Some(to) = arrows::picked(pick, clicked)
            && let Some(view) = self.show.latest().map(|update| &update.view)
        {
            let actions = arrows::actions(pick, to, view, &self.features.table().selection);
            self.send_table(actions);
        }
        self.end_control();
        true
    }

    /// A click on a player's life total on the table, with nothing of the flat layer over it,
    /// opens the number prompt that sets it, as the web's `registerPlayers` gives it Set life.
    /// Returns whether it did.
    fn life_clicked(&mut self, point: &ScenePoint) -> bool {
        let pointer = &point.pointer;
        if pointer.phase != PointerPhase::Down
            || pointer.button != Button::Primary
            || !self.at_table()
            || point.on_screen()
        {
            return false;
        }
        let Target::Life(side) = target_from_hit(&self.frame, point.hit) else {
            return false;
        };
        self.run_table_command("life.set", Target::Life(side));
        true
    }

    /// A click on `pile` let go over it: on the manual table, a library draws a card for its
    /// player. Returns whether it did.
    pub(in crate::client) fn table_library_clicked(&mut self, pile: Viewed) -> bool {
        let Viewed::Pile(Some(side), ZoneName::Library) = pile else {
            return false;
        };
        if !self.at_table() {
            return false;
        }
        self.run_table_command("library.draw", Target::Pile(side, ZoneName::Library));
        true
    }

    /// Starts a command's wait for its target, from the card it was given to.
    pub(in crate::client) fn start_pick(&mut self, command: u16, target: Target) {
        if let Target::Card(from) = target {
            self.features
                .update_table(Change::Pick(Some(Pick { command, from })));
        }
    }

    /// A sweep: the primary button going down on the empty table begins a rectangle, moving
    /// draws it once it has travelled the drag threshold, and letting go selects what it
    /// touches. Returns whether the pointer moved or ended a sweep, and so means nothing else.
    fn sweep(&mut self, point: &ScenePoint) -> bool {
        let pointer = &point.pointer;
        match pointer.phase {
            PointerPhase::Down if pointer.button == Button::Primary => {
                let empty = self.at_table()
                    && !point.on_screen()
                    && !point
                        .target
                        .is_some_and(|target| matches!(target.node, Node::Card(_) | Node::Pile(_)))
                    && point.hit.is_none_or(|index| {
                        let element = &self.frame.resolved[index as usize];
                        !matches!(element.role, Role::Card | Role::Pile | Role::Player)
                    });
                self.features.update_table(Change::Sweep(
                    empty.then_some((pointer.position, pointer.position)),
                ));
                false
            }
            PointerPhase::Move if point.captured => {
                let Some((from, _)) = self.features.table().sweep else {
                    return false;
                };
                self.features
                    .update_table(Change::Sweep(Some((from, pointer.position))));
                if point.drag.is_some() {
                    self.show_screen();
                }
                true
            }
            PointerPhase::Up if point.captured && pointer.button == Button::Primary => {
                let Some((from, _)) = self.features.table().sweep else {
                    return false;
                };
                self.features.update_table(Change::Sweep(None));
                if point.drag.is_some()
                    && let Some(view) = self.show.latest().map(|update| &update.view)
                {
                    let rect = selection::sweep_box(from, pointer.position);
                    self.features.update_table(Change::Select(selection::swept(
                        &self.frame,
                        rect,
                        view,
                    )));
                }
                self.show_screen();
                true
            }
            PointerPhase::Cancel | PointerPhase::Leave if point.captured => {
                if self.features.table().sweep.is_some() {
                    self.features.update_table(Change::Sweep(None));
                    self.show_screen();
                }
                false
            }
            _ => false,
        }
    }

    /// The cards a press on `slot` carries: the selection if the card is in it, and the card
    /// alone otherwise.
    fn carried_cards(&self, slot: ObjectId) -> Vec<ObjectId> {
        let selected = &self.features.table().selection;
        if selected.contains(&slot) {
            selected.clone()
        } else {
            vec![slot]
        }
    }

    /// The reference issued with the preview when the drag began.
    pub(in crate::client) fn table_payment(&self, slot: usize) -> Option<&TableObjectRef> {
        let slot = ObjectId(u16::try_from(slot).ok()?);
        let table = self.show.latest()?.view.table.as_ref()?;
        let selection = &self.features.table().selection;
        if (selection.len() > 1 && selection.contains(&slot)) || !table.auto_tap.contains_key(&slot)
        {
            return None;
        }
        table
            .object_actions
            .iter()
            .find(|action| action.subject == Subject::Object { slot })
            .map(|action| &action.reference)
    }

    /// While a card is held on the table, outlines where it would land under `pointer`, and
    /// stops once the press ends.
    pub(in crate::client) fn follow_landing(&mut self, point: &ScenePoint) {
        let landing = match (point.pointer.phase, self.show.pointer().held()) {
            (PointerPhase::Move, Some(slot)) => self.landing_at(slot, point),
            _ => None,
        };
        if landing != self.features.table().landing {
            self.features.update_table(Change::Landing(landing));
            self.show_screen();
        }
    }

    /// Where the card in `slot`, and the cards it carries, would land if let go at `at`, if
    /// they may land there.
    fn landing_at(&self, slot: usize, point: &ScenePoint) -> Option<drop::Destination> {
        if point.on_screen() {
            return None;
        }
        let slot = ObjectId(u16::try_from(slot).ok()?);
        let view = &self.show.latest()?.view;
        let cards = self.carried_cards(slot);
        let hit = point.hit.map(|index| &self.frame.resolved[index as usize]);
        let to = drop::destination(hit, &self.frame, point.pointer.position, view)?;
        drop::available(view, &to, &cards).then_some(to)
    }

    /// The card in `slot`, held on the table, was let go at `at`: the cards it carries land
    /// where it was let go. Several put on the top of a library open the order tray instead.
    /// On a frozen table (`manual::link`) nothing moves.
    pub(in crate::client) fn table_drop(&mut self, slot: usize, point: &ScenePoint) {
        let at = point.pointer.position;
        self.features.update_table(Change::Landing(None));
        let to = (!self.table_frozen())
            .then(|| self.landing_at(slot, point))
            .flatten();
        let Some(to) = to else {
            self.show_screen();
            return;
        };
        self.table_drop_to(slot, at, to);
    }

    /// Drops the card in `slot` (and any cards it carries) at `to`, let go at `at`, as
    /// `table_drop` does after finding the destination under the pointer. Used by both pointer
    /// drags and pick-up mode (`crate::client::pickup`).
    pub(in crate::client) fn table_drop_to(
        &mut self,
        slot: usize,
        at: Vec2,
        to: drop::Destination,
    ) {
        self.features.update_table(Change::Landing(None));
        if self.table_frozen() {
            self.show_screen();
            return;
        }
        let Ok(card) = u16::try_from(slot).map(ObjectId) else {
            return;
        };
        if to.casts()
            && let Some(spell) = self.routes.auto_tap.take()
        {
            self.send_auto_tap(card, spell);
            self.show_screen();
            return;
        }
        let cards = self.carried_cards(card);
        if to.area == Area::Pile(ZoneName::Library) && to.end == Some(End::Top) && cards.len() > 1 {
            self.order_library(to.side, cards);
            return;
        }
        let Some(view) = self.show.latest().map(|update| &update.view) else {
            return;
        };
        let actions = drop::actions(view, &self.frame, &cards, &to, at);
        self.send_table(drop::batch(actions).into_iter().collect());
        self.show_screen();
    }

    /// The places where a picked-up manual table card in `slot` (and any cards it carries) can be
    /// dropped: every pile (with top and bottom halves for a library), every declared empty-space
    /// drop region (hand and battlefield rows), and the stack when a card is on it, filtered by
    /// `drop::available`.
    pub(in crate::client) fn table_drop_places(
        &self,
        slot: usize,
    ) -> Vec<(Vec2, drop::Destination)> {
        let Some(view) = self.show.latest().map(|update| &update.view) else {
            return Vec::new();
        };
        let Ok(card) = u16::try_from(slot).map(ObjectId) else {
            return Vec::new();
        };
        let cards = self.carried_cards(card);
        let mut places = Vec::new();
        let mut push = |at: Vec2, dest: drop::Destination| {
            if drop::available(view, &dest, &cards) {
                places.push((at, dest));
            }
        };
        self.push_pile_drop_places(&mut push);
        for region in self.frame.drop_regions() {
            let Some(zone) = DropZone::from_id(region.id) else {
                continue;
            };
            let (side, area) = match zone {
                DropZone::Hand(side) => (side, Area::Hand),
                DropZone::Row(side, row) => (side, Area::Row(row)),
            };
            let rect = region.bounds;
            push(
                rect_center(rect),
                drop::Destination {
                    area,
                    side,
                    rect,
                    end: None,
                    on: None,
                },
            );
        }
        if let Some(element) = self.frame.resolved.iter().find(|element| {
            element.role == Role::Card
                && !element.state.has(StateBits::HELD)
                && matches!(
                    Place::in_frame(element.place),
                    Some(Place::Card {
                        zone: ZoneName::Stack,
                        ..
                    })
                )
        }) {
            let rect = corners_bounds(&element.corners);
            push(
                rect_center(rect),
                drop::Destination {
                    area: Area::Stack,
                    side: Side::You,
                    rect,
                    end: None,
                    on: None,
                },
            );
        }
        places
    }

    fn push_pile_drop_places(&self, push: &mut impl FnMut(Vec2, drop::Destination)) {
        let table = self.show.table();
        let camera = table.camera();
        for side in [Side::You, Side::Opponent] {
            for zone in [ZoneName::Library, ZoneName::Graveyard, ZoneName::Exile] {
                let corners = table.pile(Some(side), zone).map_or_else(
                    || {
                        let pose = table.pile_top_pose(Some(side), zone, 0);
                        camera.card_corners(pose.transform())
                    },
                    |(_, corners)| corners,
                );
                let rect = corners_bounds(&corners);
                if zone == ZoneName::Library {
                    for (frac, end) in [(0.25, End::Top), (0.75, End::Bottom)] {
                        push(
                            Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height * frac),
                            drop::Destination {
                                area: Area::Pile(ZoneName::Library),
                                side,
                                rect,
                                end: Some(end),
                                on: None,
                            },
                        );
                    }
                } else {
                    push(
                        rect_center(rect),
                        drop::Destination {
                            area: Area::Pile(zone),
                            side,
                            rect,
                            end: None,
                            on: None,
                        },
                    );
                }
            }
        }
    }

    /// A Cmd-click on the card in `slot` on the table adds it to the selection or takes it out.
    pub(in crate::client) fn table_select(&mut self, slot: ObjectId) {
        let actionable =
            (self.show.latest()).is_some_and(|update| selection::actionable(&update.view, slot));
        if actionable {
            self.features.update_table(Change::ToggleSelection(slot));
        }
    }

    /// Escape on the table, with no menu, overlay or viewer open for it to close, gives up a
    /// command's wait for its target, or else empties the selection, as the web's selection
    /// takes Escape. Returns whether it did either.
    pub(in crate::client) fn table_escape(&mut self) -> bool {
        if !self.at_table() || self.features.viewer().open().is_some() {
            return false;
        }
        if self.show.pointer().held().is_some() {
            self.cancel_gesture();
            return true;
        }
        if self.features.table().picking.is_some() {
            self.features.update_table(Change::Pick(None));
            return true;
        }
        if self.features.table().selection.is_empty() && self.features.table().sweep.is_none() {
            return false;
        }
        self.features.update_table(Change::ClearSelection);
        self.show_screen();
        true
    }

    /// Whether a press may pick up the card in `slot`, resting at `place`, on the manual table:
    /// a card on the battlefield, on the stack or in the viewer's hand that the table can act
    /// on. `None` off the table, where the open prompt decides.
    pub(in crate::client) fn table_holdable(&self, slot: usize, place: FramePlace) -> Option<bool> {
        if !self.at_table() || self.features.table().picking.is_some() {
            return None;
        }
        let Some(Place::Card { zone, side, .. }) = Place::in_frame(place) else {
            return Some(false);
        };
        let reachable = match zone {
            ZoneName::Battlefield | ZoneName::Stack => true,
            ZoneName::Hand => side == Side::You,
            _ => false,
        };
        let slot = ObjectId(u16::try_from(slot).ok()?);
        let view = &self.show.latest()?.view;
        Some(reachable && selection::actionable(view, slot))
    }

    /// The manual target at the scene pick, including the cards shown in an open viewer.
    pub(in crate::client) fn manual_pointer_target(&self, point: &ScenePoint) -> Target {
        self.manual_viewer_target(point.target)
            .unwrap_or_else(|| target_from_hit(&self.frame, point.hit))
    }

    pub(in crate::client) fn manual_viewer_target(
        &self,
        source: Option<SceneTarget>,
    ) -> Option<Target> {
        let Node::Card(slot) = source?.node else {
            return None;
        };
        let slot = ObjectId(u16::try_from(slot).ok()?);
        (self.features.viewer().open().is_some() && self.viewer_shows(slot))
            .then_some(Target::Card(slot))
    }

    /// On each frame at `now` on the manual table: the held card drops where it is let go, the
    /// selected cards wear the `selected` mark, the selection's summary stands over the highest
    /// selected permanent, and a command waiting for its target draws an arrow from its card to
    /// the mouse.
    pub(in crate::client) fn table_frame(&mut self, now: u64) {
        let table = self.features.screen == Screen::Table
            && (self.show.latest()).is_some_and(|update| update.view.table.is_some());
        if !table {
            return;
        }
        selection::mark(self.show.lit_mut(), &self.features.table().selection, now);
        self.mark_payment(now);
        // The summary follows the highest selected permanent as the table last drew it, and
        // the screen is built again only when that permanent changes.
        let over = selection::highest(&self.frame, &self.features.table().selection);
        if over != self.features.table().summary_over {
            self.features.update_table(Change::Summary(over));
            self.show_screen();
        }
        if let (Some(pick), Some(mouse)) = (self.features.table().picking, self.table_mouse()) {
            self.show.lit_mut().set_aims([arrows::aim(pick, mouse)]);
        }
    }
    /// Clears only the outlines opened by this drag. Proposals use the same mark
    /// and their scripts remain responsible for those outlines.
    fn mark_payment(&mut self, now: u64) {
        let preview = self
            .show
            .pointer()
            .held()
            .filter(|&slot| {
                self.features.table().landing.is_some_and(|to| to.casts())
                    && self
                        .routes
                        .auto_tap
                        .as_ref()
                        .is_some_and(|reference| self.table_payment(slot) == Some(reference))
            })
            .and_then(|slot| u16::try_from(slot).ok().map(ObjectId));
        let local = &mut self.routes.auto_tap_marks;
        if local.is_empty() && preview.is_none() {
            return;
        }
        let (view, lit) = self.show.latest_and_lit_mut();
        let Some(table) = view.and_then(|view| view.table.as_ref()) else {
            local.clear();
            return;
        };
        let sources = preview
            .and_then(|slot| table.auto_tap.get(&slot))
            .map_or(&[][..], Vec::as_slice);
        let proposals = table.proposal_marks.as_deref().unwrap_or_default();
        let at = Interval { from: now, to: now };
        let outline = |slot| {
            Span::Mark(MarkSpan {
                mark: Mark::Suggested,
                on: Subject::Object { slot },
            })
        };
        local.retain(|&slot| {
            if proposals.contains(&slot) {
                return false;
            }
            if sources.contains(&slot) {
                return true;
            }
            lit.end(&outline(slot), at);
            false
        });
        for &slot in sources {
            let span = outline(slot);
            if lit
                .open()
                .iter()
                .any(|open| open.span == span && open.ends.is_none())
            {
                continue;
            }
            lit.begin(span, at);
            if !local.contains(&slot) {
                local.push(slot);
            }
        }
    }
}

fn rect_center(rect: Rect) -> Vec2 {
    Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

fn corners_bounds(corners: &[Vec2; 4]) -> Rect {
    let low = (corners.iter()).fold(Vec2::INFINITY, |low, &corner| low.min(corner));
    let high = (corners.iter()).fold(Vec2::NEG_INFINITY, |high, &corner| high.max(corner));
    Rect {
        x: low.x,
        y: low.y,
        width: high.x - low.x,
        height: high.y - low.y,
    }
}
