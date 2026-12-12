//! Where the cards a prompt holds up lie (docs/vellum-3d.md, "Objects and placement"): a port of
//! the web interface's `laidOut` (`ui/src/stage/tray.ts`). One pile is laid out in rows about the
//! middle of the space, as many as it takes. Two are boxes side by side, each a row as long as
//! the tray holds cards, so that a box keeps its place whatever is moved between them, or on a
//! phone, which is too narrow for that, one box over the other (`TraySpace::second`). Two kinds
//! of split are laid out apart from that, as the web lays them out:
//!
//! - Cards picked out of the library from among the rest (`TrayKind::Fan`, the web's `picks`)
//!   lie in one overlapping fan of full-size cards in the order they were dealt, as Arena's
//!   "Choose Two" browser has them, with no boxes; the prompt's marks say which are picked.
//!   A pick from a library (`TrayKind::RevealPick`) lies in the same fan. Where the cards do
//!   not fit, the fan scrolls and stacks the cards scrolled past an end at that end, as
//!   Arena's search browser does (`0VsYGs88NXA 26:50`).
//! - Cards put back from the hand onto the library (`TrayKind::PutBack`) lie as the hand and the
//!   library do: the library face down at the left with the cards put on it fanned down its
//!   face, and the hand fanned at the right. Each pile still has a box where a card let go lands
//!   in it, drawn with no edges.
//!
//! The web lays a tray out on its 1600 by 900 stage, in the space `desktopTray`
//! (`ui/src/stage/desktop.ts`) gives. Here the same space is measured in stage pixels of a stage
//! as tall as the window, with bounds from the layout profile. Each card is placed relative
//! to the camera, so that the tray keeps its size and place on screen at any window shape.
//!
//! The phone's tray takes its bands from the layout profile. The toolkit fits the
//! cards and provides the viewport for rows and columns that scroll.

use glam::{Quat, Vec2};
use std::ops::Range;
use vellum_protocol::protocol::ObjectId;

use super::Camera;
use kit_base::data::Card;
use kit_base::data::profiles::TrayTuning;
use kit_base::pose::Pose;
use kit_space::arrange::Grid;
use kit_space::arrange::screen::{ScreenFit, ScreenGroup, ScreenLayout, ScreenView};
use kit_ui::input::{Rect, Size};

mod put_back;
mod scry;

use put_back::{library_at, put_back};

/// The space a layout gives a tray and the sizes it lays one out at, in stage pixels of a stage
/// `stage_height` tall and as wide as the window's shape makes it, as the web's `TraySpace`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraySpace {
    pub stage_height: f32,
    /// The top of the space, and how tall it is.
    pub y: f32,
    pub height: f32,
    /// How far across the stage the space reaches.
    pub across: Across,
    /// Where the second of two piles lies, where the layout gives it a space of its own under
    /// the first (the web's `TraySpace.second`): a phone is too narrow for two boxes side by
    /// side. None on the desktop.
    pub second: Option<Second>,
    /// A separate band for picks that fit in one full-size row.
    pub(crate) pick: Option<Rect>,
    /// The widest and the narrowest a card is drawn.
    pub most: f32,
    pub least: f32,
    /// Between two cards, and between a box's edge and its cards.
    pub gap: f32,
    /// Extra spacing for overlap in the phone profile, in stage pixels.
    pub least_step: f32,
    /// The minimum press square, in logical points.
    pub grid_target: f32,
    /// The strip over a box's cards that says what the pile is.
    pub heading: f32,
    pub tuning: TrayTuning,
    /// The card the tray holds up, whose shape sets how tall a card of a given width is.
    pub card: Card,
}

impl TraySpace {
    /// The space on a window of `size`, in logical points of the window, and how many logical
    /// points a stage pixel is.
    #[must_use]
    pub fn on_window(&self, size: Size) -> (Rect, f32) {
        let per_point = self.stage_height / size.height;
        let (left, wide) = across(self, size.width * per_point);
        let rect = Rect {
            x: left / per_point,
            y: self.y / per_point,
            width: wide / per_point,
            height: self.height / per_point,
        };
        (rect, 1.0 / per_point)
    }
}

/// How far across the stage a tray's space reaches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Across {
    /// About the stage's middle, as the web's `desktopTray` gives it: at most `half_most` either
    /// side of the middle, and its right edge at least `stack_side` from the stage's right edge,
    /// clear of the stack (`middle - fromMiddle(150)` and `STACK.x - 16 - middle`).
    Middle { half_most: f32, stack_side: f32 },
    /// Between fixed edges of the stage, as the web's `phoneTray` gives it: the phone's column.
    Column { left: f32, width: f32 },
}

/// The band of the stage the second of two piles lies in, across the same width as the first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Second {
    pub y: f32,
    pub height: f32,
}

/// How a tray of piles is laid out, as the web's `Tray.picks` and `Tray.putBack` say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TrayKind {
    /// Each pile in a box of its own, side by side (one pile lays out in unboxed rows).
    #[default]
    Boxes,
    /// A single row or grid of cards the player can pick.
    Pick,
    /// One scrolling fan of full-size cards, regardless of the number revealed: a pick from a
    /// library, or of cards revealed from one.
    RevealPick,
    /// One pile in a single centred box (a split whose other pile is closed and empty).
    SingleBox,
    /// Surveilled cards are sorted between a graveyard and a library with a visible card back.
    Surveil,
    /// The first pile's cards picked out of the second's, which stay in the library: every card
    /// in one fan, in `order`, the order they were dealt in, kept from the tray up before so
    /// that a card clicked stays where it lies.
    Fan { order: Vec<ObjectId> },
    /// The second pile's cards put back from the hand onto the library, the first pile.
    PutBack,
    /// A scry's bottom pile, then its top pile, in one row with the library's card back
    /// between them (`scry`).
    Scry,
}

/// The cards a prompt holds up: one or two piles, each its cards' slots in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub piles: Vec<Vec<ObjectId>>,
    /// How many cards each pile of two is laid out for, where the prompt says it must come to
    /// hold so many, as the web's `Heap.room`. A pile with none here is laid out for every card
    /// the tray holds, so that its box keeps its place whatever is moved between the piles.
    pub rooms: Vec<Option<usize>>,
    pub kind: TrayKind,
}

/// Where the cards of a tray lie, seen through the camera: one pose for each card, by slot, in
/// the order of the piles and then of their cards; and, for a put-back, each card back the
/// library is drawn with, the deepest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrayPoses {
    pub cards: Vec<(ObjectId, Pose)>,
    pub library: Vec<Pose>,
    pub(super) arrangement: TrayArrangement,
}

/// The fitted tray and the outer areas where the game accepts drops.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct TrayArrangement {
    pub grids: Vec<TrayGrid>,
    boxes: Vec<Rect>,
    library: Option<Rect>,
    column: Vec<f32>,
    /// For a scry, the middle of each place in its row from left to right, the back's among
    /// them, in stage pixels of the row's content.
    row: Vec<f32>,
}

/// A grid's viewport and its cards in `TrayPoses::cards`, in logical points.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TrayGrid {
    pub cards: Range<usize>,
    pub view: ScreenView,
    pub name: String,
    pub labels: Vec<String>,
    /// The item of `view` that each card of `cards` is, where they differ: a fan is laid out
    /// in the dealt order and its cards are kept in pile order. Empty when card `i` is item `i`.
    items: Vec<usize>,
}

impl TrayGrid {
    /// The item of `view` that the grid's card `index` is.
    fn item(&self, index: usize) -> usize {
        self.items.get(index).copied().unwrap_or(index)
    }

    /// Where the grid's card `index`, laid at `pose`, shows at the current scroll
    /// (`ScreenView::pose_of`).
    pub fn pose_of(&self, camera: &Camera, index: usize, pose: Pose) -> Pose {
        self.view
            .pose_of(camera, self.item(index), pose, DEPTH_STEP)
    }

    /// Where the grid's card `index`, laid at `pose`, would show if the grid were scrolled to
    /// `offset` (`ScreenView::pose_of`), without scrolling it.
    pub fn pose_scrolled_to(&self, camera: &Camera, index: usize, pose: Pose, offset: f32) -> Pose {
        let mut view = self.view.clone();
        view.scroll_to(offset);
        view.pose_of(camera, self.item(index), pose, DEPTH_STEP)
    }

    /// Whether the grid's card `index` lies under the top of the stack at an end of a fan
    /// (`ScreenView::tucked`).
    pub fn tucked(&self, index: usize) -> bool {
        self.view.tucked(self.item(index))
    }

    /// Whether nothing of the grid's card `index` shows under the top of the stack at an end of
    /// a fan (`ScreenView::buried`).
    pub fn buried(&self, index: usize) -> bool {
        self.view.buried(self.item(index))
    }
}

/// A tray laid out on the stage, as the web's `Laid`: where each card lies, in the order of the
/// piles and then of their cards; the box of each pile of a tray of two, where a card let go
/// lands in it; and for a put-back, where the library is drawn and the top edge of each place
/// in its column, the deepest first, as many as the library's pile can come to hold.
struct Laid {
    spots: Vec<Spot>,
    /// The outer drop areas in stage pixels until `laid_out` converts them to logical points.
    boxes: Vec<Rect>,
    library: Option<Rect>,
    /// Where a scry's library back lies in its row, where it is drawn among the cards.
    library_spot: Option<Spot>,
    column: Vec<f32>,
    row: Vec<f32>,
    grids: Vec<ScreenLayout>,
    /// The item of its grid's layout that each spot is, where the spots are not in the
    /// layout's order (`TrayGrid::items`). Empty when spot `i` is item `i`.
    items: Vec<usize>,
}

impl Laid {
    fn of(spots: Vec<Spot>, boxes: Vec<Rect>) -> Self {
        Self {
            spots,
            boxes,
            library: None,
            library_spot: None,
            column: Vec::new(),
            row: Vec::new(),
            grids: Vec::new(),
            items: Vec::new(),
        }
    }
}

/// A card's place on the stage: its top left corner, its width, how far it is turned clockwise
/// in degrees, and where it comes in the order the cards are drawn, the deepest first.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    x: f32,
    y: f32,
    width: f32,
    turn: f32,
    drawn: usize,
}

/// The space's left edge and width on a stage `stage_width` wide.
fn across(space: &TraySpace, stage_width: f32) -> (f32, f32) {
    match space.across {
        Across::Middle {
            half_most,
            stack_side,
        } => {
            let middle = stage_width / 2.0;
            let half = half_most.min(middle - stack_side).max(0.0);
            (middle - half, 2.0 * half)
        }
        Across::Column { left, width } => (left, width),
    }
}

impl TraySpace {
    fn press(&self) -> f32 {
        self.grid_target + 0.01 // scene-literals: 0.01 covers rounding when projecting the tray.
    }

    fn fit(&self) -> ScreenFit {
        ScreenFit {
            aspect: self.card.height / self.card.width,
            most: self.most,
            least: self.least,
            gap: self.gap,
            press: self.press().max(self.least_step),
        }
    }

    fn region(&self, (left, wide): (f32, f32)) -> Rect {
        Rect {
            x: left,
            y: self.y,
            width: wide.max(0.0),
            height: self.height.max(0.0),
        }
    }
}

impl Laid {
    fn from_grid(layout: ScreenLayout) -> Self {
        let mut laid = Self::of(Vec::with_capacity(layout.items.len()), Vec::new());
        laid.grid(layout);
        laid
    }

    fn grid(&mut self, layout: ScreenLayout) {
        let start = self.spots.len();
        self.spots
            .extend(layout.items.iter().enumerate().map(|(index, item)| Spot {
                x: item.rect.x,
                y: item.rect.y,
                width: item.rect.width,
                turn: item.turn,
                drawn: start + index,
            }));
        self.grids.push(layout);
    }

    fn into_arrangement(self, units_per_point: f32) -> TrayArrangement {
        let mut start = 0;
        let grids = self
            .grids
            .into_iter()
            .map(|layout| {
                let end = start + layout.items.len();
                let grid = TrayGrid {
                    items: self
                        .items
                        .get(start..end)
                        .map(<[_]>::to_vec)
                        .unwrap_or_default(),
                    cards: start..end,
                    view: layout.view(units_per_point),
                    name: String::new(),
                    labels: Vec::new(),
                };
                start = end;
                grid
            })
            .collect();
        TrayArrangement {
            grids,
            boxes: self.boxes,
            library: self.library,
            column: self.column,
            row: self.row,
        }
    }
}

/// The dealt order sets the placement and draw order. The result follows pile order.
fn fan(piles: &[Vec<ObjectId>], order: &[ObjectId], space: &TraySpace, span: (f32, f32)) -> Laid {
    let layout =
        space
            .fit()
            .scrolling_fan(order.len(), space.region(span), space.tuning.fan.into());
    let mut laid = Laid::from_grid(layout);
    laid.items = dealt_indices(piles, order);
    laid.spots = laid.items.iter().map(|&index| laid.spots[index]).collect();
    laid
}

/// The index in `order` of each card of `piles`, in the piles' order.
fn dealt_indices(piles: &[Vec<ObjectId>], order: &[ObjectId]) -> Vec<usize> {
    (piles.iter().flatten())
        .map(|card| order.iter().position(|dealt| dealt == card).unwrap_or(0))
        .collect()
}

/// The room each pile of `held` is laid out for: what it must come to hold, or all the tray holds.
fn rooms_of(held: &Held) -> Vec<usize> {
    let total = held.piles.iter().map(Vec::len).sum();
    (0..held.piles.len())
        .map(|i| held.rooms.get(i).copied().flatten().unwrap_or(total).max(1))
        .collect()
}

/// Piles of `counts` cards laid out in `span`: one unboxed pile in rows, otherwise in boxes
/// with room for `rooms` (every card of the tray for a pile with none).
fn laid_piles(
    counts: &[usize],
    rooms: &[Option<usize>],
    space: &TraySpace,
    span: (f32, f32),
    boxed_single: bool,
) -> Laid {
    if counts.len() == 1 && !boxed_single {
        return Laid::from_grid(space.fit().rows(counts[0], space.region(span)));
    }
    let total = counts.iter().sum();
    let groups: Vec<_> = counts
        .iter()
        .enumerate()
        .map(|(index, &count)| ScreenGroup {
            count,
            room: rooms.get(index).copied().flatten().unwrap_or(total),
        })
        .collect();
    let band = space.region(span);
    let second = space.second.map(|second| Rect {
        y: second.y,
        height: second.height.max(0.0),
        ..band
    });
    let mut laid = Laid::of(Vec::with_capacity(total), Vec::with_capacity(groups.len()));
    for group in space.fit().groups(&groups, band, second, space.heading) {
        laid.boxes.push(group.bounds);
        laid.grid(group.layout);
    }
    laid
}

/// The library's back takes space within its box even when every viewed card goes to
/// the graveyard. Keep the viewed cards' ordinary drop order and scrolling.
fn surveil(graveyard: usize, library: usize, space: &TraySpace, span: (f32, f32)) -> Laid {
    let room = graveyard + library;
    let mut laid = laid_piles(
        &[graveyard, library],
        &[Some(room), Some(room + 1)],
        space,
        span,
        false,
    );
    if space.second.is_none() {
        // Keep the boxes clear of each other and the stack while placing the library at the center.
        let center = span.0 + span.1 / 2.0;
        let [grave, deck] = [laid.boxes[0], laid.boxes[1]];
        let right_edge = span.0 + span.1;
        let deck_left = (center - deck.width / 2.0).clamp(
            f32::min(2.0 * space.gap + grave.width, right_edge - deck.width),
            right_edge - deck.width,
        );
        let graveyard_fraction = 0.16; // scene-literals: 0.16 table-width fraction at 3SEgIYXJgdQ 7:04.7.
        let grave_left = (2.0 * center * graveyard_fraction - grave.width / 2.0).clamp(
            space.gap,
            (deck_left - grave.width - space.gap).max(space.gap),
        );
        for (index, (left, range)) in [(grave_left, 0..graveyard), (deck_left, graveyard..room)]
            .into_iter()
            .enumerate()
        {
            let delta = left - laid.boxes[index].x;
            laid.boxes[index].x = left;
            laid.grids[index].viewport.x += delta;
            for item in &mut laid.grids[index].items {
                item.rect.x += delta;
            }
            for spot in &mut laid.spots[range] {
                spot.x += delta;
            }
        }
    }
    let grid = &mut laid.grids[1];
    let area = grid.viewport;
    let width = area.height * space.card.width / space.card.height;
    let right = area.x + area.width - width;
    let offset = width * 0.2; // scene-literals: 0.2 relative offset for the back behind a card.
    let back = grid.items.first().map_or_else(
        || f32::midpoint(area.x, right),
        |item| (item.rect.x - offset).max(area.x),
    );
    let shift = (grid.items.last().map_or(0.0, |last| right - last.rect.x)).clamp(0.0, offset);
    for (item, spot) in grid.items.iter_mut().zip(&mut laid.spots[graveyard..]) {
        item.rect.x += shift;
        spot.x += shift;
    }
    laid.library = Some(Rect {
        x: back,
        width,
        ..area
    });
    laid
}

/// `held` laid out in `space` on a stage `stage_width` wide, as the web's `laidOut`.
fn laid_out(held: &Held, mut space: TraySpace, size: Size) -> Laid {
    let (per_point, stage_width) = stage_of(&space, size);
    space.grid_target *= per_point;
    let space = &space;
    let span = across(space, stage_width);
    let mut laid = match (&held.kind, held.piles.as_slice()) {
        (TrayKind::Pick, [cards]) => Laid::from_grid(
            space
                .fit()
                .rows(cards.len(), pick_region(space, span, cards.len())),
        ),
        (TrayKind::PutBack, [_, _]) => put_back(held, space, span),
        (TrayKind::Scry, [_, _]) => scry::scry(held, space, span),
        (TrayKind::Surveil, [graveyard, library]) => {
            surveil(graveyard.len(), library.len(), space, span)
        }
        (TrayKind::Fan { order }, _) => fan(&held.piles, order, space, span),
        (TrayKind::RevealPick, [cards]) => Laid::from_grid(space.fit().scrolling_fan(
            cards.len(),
            pick_region(space, span, cards.len()),
            space.tuning.fan.into(),
        )),
        (kind, _) => {
            let counts: Vec<usize> = held.piles.iter().map(Vec::len).collect();
            let boxed = *kind == TrayKind::SingleBox;
            laid_piles(&counts, &held.rooms, space, span, boxed)
        }
    };
    for area in &mut laid.boxes {
        area.x /= per_point;
        area.y /= per_point;
        area.width /= per_point;
        area.height /= per_point;
    }
    laid
}

/// Where a pick of `count` cards lies: the space's pick band, centred in the safe area, when
/// the cards fit side by side in it, and otherwise the tray's span.
fn pick_region(space: &TraySpace, span: (f32, f32), count: usize) -> Rect {
    (space.pick)
        .filter(|band| count <= Grid::fitting_columns(band.width, space.most, space.gap))
        .unwrap_or_else(|| space.region(span))
}

/// Stage pixels per logical point of a window `size`, and the width of the stage it shows.
fn stage_of(space: &TraySpace, size: Size) -> (f32, f32) {
    let per_point = space.stage_height / size.height;
    (per_point, size.width * per_point)
}

/// The part of a window `size` that `space` gives a prompt's tray, in logical points: the
/// space's band of the stage, as wide as it may reach about the middle, as the web's
/// `desktopTray` gives it.
#[must_use]
pub fn tray_area(space: TraySpace, size: Size) -> Rect {
    space.on_window(size).0
}

/// The box of each pile of `held`, laid out in `space`, on a window `size`, in logical points,
/// as the web's `TrayUnder` draws them: none for a tray of one pile or a fan.
#[must_use]
pub fn tray_boxes(held: &Held, space: TraySpace, size: Size) -> Vec<Rect> {
    laid_out(held, space, size).boxes
}

/// Where the card `carried` let go at `point`, in logical points of a window `size`, lands in
/// `held` laid out in `space`, as the web's `landing`: the index of the pile whose box the point
/// is in, and before which of that pile's cards, counting those whose middle lies left of the
/// point (the pile's length for its end). On the library of a put-back it lands in the place of
/// the library's column nearest to the point (`library_at`). None outside every box, and in a
/// tray of one pile or a fan, which have no order to give.
#[must_use]
pub fn landing(
    held: &Held,
    space: TraySpace,
    size: Size,
    point: Vec2,
    carried: ObjectId,
) -> Option<(usize, usize)> {
    let (per_point, _) = stage_of(&space, size);
    laid_out(held, space, size)
        .into_arrangement(per_point)
        .landing(held, point, carried)
}

impl TrayArrangement {
    pub(super) fn pile_at(&self, point: Vec2) -> Option<usize> {
        self.boxes.iter().position(|area| {
            area.width > 0.0
                && area.height > 0.0
                && (area.x..=area.x + area.width).contains(&point.x)
                && (area.y..=area.y + area.height).contains(&point.y)
        })
    }

    pub fn landing(&self, held: &Held, point: Vec2, carried: ObjectId) -> Option<(usize, usize)> {
        let pile = self.pile_at(point)?;
        let view = &self.grids[pile].view;
        let viewport = view.region();
        if viewport.width <= 0.0 || viewport.height <= 0.0 {
            return None;
        }
        if held.kind == TrayKind::Scry {
            let x = view.content_point(point).x;
            return Some(scry::landing(held, &self.row, x, carried));
        }
        let at = if let (0, Some(library), TrayKind::PutBack) = (pile, self.library, &held.kind) {
            library_at(
                &held.piles[0],
                &self.column,
                library,
                view.content_point(point),
                carried,
            )
        } else {
            view.insertion_at(point)
        };
        Some((pile, at))
    }
}

/// The pose, seen through `camera`, of a card at `area`'s top left corner and `area.width`
/// wide, turned `turn` degrees clockwise, `depth` millimetres in front of the eye.
fn screen_pose(
    camera: &Camera,
    space: &TraySpace,
    stage_width: f32,
    (x, y, width): (f32, f32, f32),
    turn: f32,
    depth: f32,
) -> Pose {
    let height = space.fit().size(width).y;
    let centre = Vec2::new(x + width / 2.0, y + height / 2.0);
    let ndc = Vec2::new(
        centre.x / stage_width * 2.0 - 1.0,
        1.0 - centre.y / space.stage_height * 2.0,
    );
    // Turning about the camera's z, which points at the viewer, turns a card counterclockwise.
    let rotation = Quat::from_rotation_z(-turn.to_radians());
    camera.screen_pose(ndc, depth, rotation, height / space.stage_height)
}

/// How many millimetres nearer the eye each card of a tray lies than the card drawn before it.
const DEPTH_STEP: f32 = 1.0;

/// Where each card of `laid` lies, seen through `camera`; a card drawn later lies nearer the eye.
#[expect(clippy::cast_precision_loss, reason = "a tray holds a few dozen cards")]
fn poses(laid: &Laid, space: &TraySpace, stage_width: f32, camera: &Camera) -> Vec<Pose> {
    (laid.spots.iter())
        .map(|spot| {
            let depth = space.tuning.depth - DEPTH_STEP * spot.drawn as f32;
            let at = (spot.x, spot.y, spot.width);
            screen_pose(camera, space, stage_width, at, spot.turn, depth)
        })
        .collect()
}

/// Where each card of `piles`, one pile or two, each its cards in order, lies held up in
/// `space`, seen through `camera`: one pose for each card, in the order of the piles and then
/// of their cards. Each is face up and faces the camera; a later card lies nearer the eye.
/// Each of two piles is laid out in a box with room for the cards it holds.
#[must_use]
pub fn tray<T>(piles: &[&[T]], mut space: TraySpace, camera: &Camera) -> Vec<Pose> {
    let (per_point, stage_width) = stage_of(&space, camera.window.size);
    space.grid_target *= per_point;
    let counts: Vec<usize> = piles.iter().map(|pile| pile.len()).collect();
    let rooms: Vec<Option<usize>> = counts.iter().copied().map(Some).collect();
    let span = across(&space, stage_width);
    let laid = laid_piles(&counts, &rooms, &space, span, false);
    poses(&laid, &space, stage_width, camera)
}

/// Where each card of `held` lies held up in `space`, seen through `camera`, and each card back
/// a put-back's library is drawn with: as many as `deck_backs`, each `deck_offset` stage pixels
/// from the one over it, so that the library's edge shows as a deck's does (the web's `Library`
/// in `ui/src/stage/Tray.tsx`), all behind the cards of the tray.
#[must_use]
pub fn tray_poses(held: &Held, space: TraySpace, camera: &Camera) -> TrayPoses {
    let (per_point, stage_width) = stage_of(&space, camera.window.size);
    let laid = laid_out(held, space, camera.window.size);
    let cards: Vec<_> = (held.piles.iter().flatten().copied())
        .zip(poses(&laid, &space, stage_width, camera))
        .collect();
    let backs = if held.kind == TrayKind::Surveil {
        1
    } else {
        space.tuning.put_back.deck_backs
    };
    // A scry's back lies in its row, turned as its place there is and drawn among the cards:
    // its deck's deeper backs lie less than a millimetre apart, in front of the card before it.
    let (turn, front, apart) = laid.library_spot.map_or(
        (0.0, space.tuning.depth + 1.0, 1.0),
        #[expect(clippy::cast_precision_loss, reason = "a tray holds a few dozen cards")]
        |spot| {
            let backs = space.tuning.put_back.deck_backs.max(1) as f32;
            (
                spot.turn,
                space.tuning.depth - spot.drawn as f32,
                0.9 / backs, // scene-literals: 0.9 mm keeps a deck's backs before the card behind.
            )
        },
    );
    let library = (laid.library.into_iter())
        .flat_map(|area| {
            (0..backs).map(move |index| {
                let under = if held.kind == TrayKind::Surveil {
                    0.0
                } else {
                    space.tuning.put_back.steps_under(index)
                };
                let offset = space.tuning.put_back.deck_offset * under;
                let at = (area.x + offset.x, area.y + offset.y, area.width);
                let depth = front + under * apart;
                screen_pose(camera, &space, stage_width, at, turn, depth)
            })
        })
        .collect();
    let mut arrangement = laid.into_arrangement(per_point);
    for (index, grid) in arrangement.grids.iter_mut().enumerate() {
        grid.name = format!("tray grid {}", index + 1);
        grid.labels = cards[grid.cards.clone()]
            .iter()
            .map(|(slot, _)| format!("card box #{}", slot.0))
            .collect();
    }
    TrayPoses {
        cards,
        library,
        arrangement,
    }
}
