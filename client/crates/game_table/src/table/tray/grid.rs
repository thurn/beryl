//! The shown boxes and scroll viewports of game-prompt trays.

use glam::Vec2;
use kit_base::geometry::Rect;
use kit_base::pose::Pose;
use kit_frame::frame::{
    ElementId, FrameBuilder, NameRef, Place, Resolved, Role, StateBits, TRAY_CARD_BOX_IDS,
    TRAY_GRID_IDS,
};
use kit_scene::hit::{contains, intersection};
use kit_ui::scroll::Viewport;
use vellum_protocol::protocol::ObjectId;

use super::super::Table;
use super::super::tray_layout::{Held, TrayGrid, TrayKind};
use super::SceneObject;

impl Table {
    /// A tray grid's offset and range, through the same recognizer as other scrollers.
    #[must_use]
    pub fn tray_viewport(&self, index: usize) -> Option<Viewport> {
        let view = &self.tray.arrangement.grids.get(index)?.view;
        let clip = view.clip()?;
        let along = view.scroll_direction();
        Some(
            Viewport::points(
                along * view.offset(),
                along * view.limit(),
                Vec2::new(clip.width, clip.height),
            )
            .directional(),
        )
    }

    /// Where a tray grid that scrolls sideways lies and how far it is scrolled, which the slider
    /// under it shows. None for a grid whose cards all fit, or that scrolls up and down: Arena
    /// draws its slider only under a fan with more cards than it shows.
    #[must_use]
    pub fn tray_scroll(&self, index: usize) -> Option<TrayScroll> {
        let view = &self.tray.arrangement.grids.get(index)?.view;
        (view.scroll_direction() == Vec2::X && view.limit() > 0.0).then_some(())?;
        Some(TrayScroll {
            grid: index,
            region: view.clip()?,
            bottom: view.lowest()?,
            offset: view.offset(),
            limit: view.limit(),
        })
    }

    /// The rectangle on the window that a tray grid's cards are clipped to, if it scrolls.
    #[must_use]
    pub fn tray_clip_rect(&self, index: usize) -> Option<Rect> {
        self.tray.arrangement.grids.get(index)?.view.clip()
    }

    /// Sets the grid's offset. The clipping rectangle stays in place.
    pub fn scroll_tray(&mut self, index: usize, offset: f32) {
        if let Some(grid) = self.tray.arrangement.grids.get_mut(index) {
            grid.view.scroll_to(offset);
        }
    }

    /// Where a dragged card lands in the tray, accounting for the viewport's scroll.
    #[must_use]
    pub fn tray_landing(
        &self,
        held: &Held,
        point: Vec2,
        carried: ObjectId,
    ) -> Option<(usize, usize)> {
        // The drop command uses the prompt's pile indices. They must still describe the tray
        // that supplied the visible cards.
        if self.held.as_ref()? != held {
            return None;
        }
        self.tray.arrangement.landing(held, point, carried)
    }

    /// The point at which a card let go lands at the end of the cards shown in box `pile` of
    /// the tray: just inside the right edge of its viewport, halfway down. `None` for a pile
    /// with no box, or a box with no viewport.
    #[must_use]
    pub fn tray_drop_point(&self, pile: usize) -> Option<Vec2> {
        // A scry's piles share one row: a card lands at the bottom of the library at the
        // row's left end, and on its top at the right end.
        if self
            .held
            .as_ref()
            .is_some_and(|held| held.kind == TrayKind::Scry)
        {
            let region = self.tray.arrangement.grids.first()?.view.region();
            let x = if pile == 0 {
                region.x + 1.0
            } else {
                region.x + region.width - 1.0
            };
            return (region.width > 2.0).then(|| Vec2::new(x, region.y + region.height / 2.0));
        }
        let region = self.tray.arrangement.grids.get(pile)?.view.region();
        (region.width > 1.0 && region.height > 0.0).then(|| {
            Vec2::new(
                region.x + region.width - 1.0,
                region.y + region.height / 2.0,
            )
        })
    }

    /// The nearest slot in the order tray, measured from its resting positions.
    #[must_use]
    pub fn tray_order_slot(&self, point: Vec2) -> Option<usize> {
        let arrangement = &self.tray.arrangement;
        let pile = arrangement.pile_at(point)?;
        let grid = arrangement.grids.get(pile)?;
        let distance = |(index, pose)| {
            let area = self.grid_box(grid.pose_of(self.camera(), index, pose));
            let center = Vec2::new(area.x + area.width / 2.0, area.y + area.height / 2.0);
            point.distance_squared(center)
        };
        self.tray.poses[grid.cards.clone()]
            .iter()
            .enumerate()
            .min_by(|(a, pa), (b, pb)| distance((*a, pa.1)).total_cmp(&distance((*b, pb.1))))
            .map(|(index, _)| index)
    }

    /// Where the order tray's resting slot `index` is centred: the point that
    /// `tray_order_slot` takes back to `index`, at which a card moved by keys is held.
    #[must_use]
    pub fn tray_order_point(&self, index: usize) -> Option<Vec2> {
        let grid = self.tray.arrangement.grids.first()?;
        let &(_, pose) = self.tray.poses.get(grid.cards.clone())?.get(index)?;
        let area = self.grid_box(grid.pose_of(self.camera(), index, pose));
        Some(Vec2::new(
            area.x + area.width / 2.0,
            area.y + area.height / 2.0,
        ))
    }

    /// The grid containing this card in the tray.
    #[must_use]
    pub fn tray_grid_index(&self, slot: usize) -> Option<usize> {
        let index = self
            .tray
            .poses
            .iter()
            .position(|(card, _)| usize::from(card.0) == slot)?;
        self.tray
            .arrangement
            .grids
            .iter()
            .position(|grid| grid.cards.contains(&index))
    }

    /// The scrolling tray grid whose region holds `point`, in logical points.
    #[must_use]
    pub fn tray_grid_at(&self, point: Vec2) -> Option<usize> {
        (self.tray.arrangement.grids.iter()).position(|grid| {
            grid.view.clip().is_some_and(|clip| {
                (clip.x..=clip.x + clip.width).contains(&point.x)
                    && (clip.y..=clip.y + clip.height).contains(&point.y)
            })
        })
    }

    /// Whether the card in `slot` lies in the stack at an end of a scrolling fan, under the
    /// stack's top card, where only its edge shows (`ScreenView::tucked`).
    pub(in crate::table) fn tray_tucked(&self, slot: usize) -> bool {
        self.tray_grid_item(slot)
            .is_some_and(|(grid, index)| grid.tucked(index))
    }

    /// Whether the card in `slot` lies in the stack at an end of a scrolling fan where nothing of
    /// it shows (`ScreenView::buried`), so that it is not drawn.
    pub(in crate::table) fn tray_buried(&self, slot: usize) -> bool {
        self.tray_grid_item(slot)
            .is_some_and(|(grid, index)| grid.buried(index))
    }

    /// The grid holding the card in `slot`, and the card's index within it.
    fn tray_grid_item(&self, slot: usize) -> Option<(&TrayGrid, usize)> {
        let at = (self.tray.poses.iter()).position(|(card, _)| usize::from(card.0) == slot)?;
        let grid = (self.tray.arrangement.grids.iter()).find(|grid| grid.cards.contains(&at))?;
        Some((grid, at - grid.cards.start))
    }

    /// Shifts the tray destination with the scroll offset. An item entering a box that
    /// fits wholly inside the viewport can fly in from outside it.
    pub(super) fn tray_grid_rest(&self, slot: usize, object: &mut SceneObject) -> Option<Rect> {
        let (grid, index) = self.tray_grid_item(slot)?;
        grid.view.clip()?;
        object.pose = grid.pose_of(self.camera(), index, object.pose);
        self.tray_clip(slot)
    }

    /// Where the card in `slot` starts a flight out of the tray, given `drawn`, where the tray
    /// draws it, and `rest`, where the grid lays it unscrolled. A card scrolled out of its
    /// grid's viewport is not drawn there, so a flight from `drawn` would begin and mostly
    /// travel out of the window. It starts instead from the viewport's edge nearest to it, as
    /// if the grid were scrolled just far enough to show it. This is the case when the answer
    /// to a prompt names a card the viewer had not scrolled to, as an agent's choice does.
    pub(super) fn tray_start(&self, slot: usize, rest: Pose, drawn: Pose) -> Pose {
        let Some((grid, index)) = self.tray_grid_item(slot) else {
            return drawn;
        };
        let Some(clip) = grid.view.cut() else {
            return drawn;
        };
        let shown = self.grid_box(drawn);
        if intersection(shown, clip).is_some() {
            return drawn;
        }
        let along = grid.view.scroll_direction();
        let span = |rect: Rect| {
            let start = Vec2::new(rect.x, rect.y).dot(along);
            (start, start + Vec2::new(rect.width, rect.height).dot(along))
        };
        let ((start, end), (low, high)) = (span(shown), span(clip));
        let delta = if start < low { start - low } else { end - high };
        grid.pose_scrolled_to(self.camera(), index, rest, grid.view.offset() + delta)
    }

    pub(super) fn clip_tray_card(&self, object: &mut SceneObject, clip: Option<Rect>) {
        if let Some(clip) = clip {
            object.visible &= intersection(self.grid_box(object.pose), clip).is_some();
        }
    }

    pub(in crate::table) fn tray_clip(&self, slot: usize) -> Option<Rect> {
        let (grid, index) = self.tray_grid_item(slot)?;
        let clip = grid.view.cut()?;
        if self.tray.share(self.tray.now).is_some() {
            let (_, pose) = *self.tray.poses.get(grid.cards.start + index)?;
            let pose = grid.pose_of(self.camera(), index, pose);
            if contains(clip, self.grid_box(pose)) {
                return None;
            }
        }
        Some(clip)
    }

    fn grid_box(&self, pose: kit_base::pose::Pose) -> Rect {
        kit_scene::hit::corner_bounds(self.camera().card_corners(pose.transform()))
    }

    /// Declares which part of each grid shows each scene object. The table draws and
    /// animates the object itself, so these boxes take no pointer input.
    pub(in crate::table) fn write_tray_grids(&self, builder: &mut FrameBuilder) {
        for (index, grid) in self.tray.arrangement.grids.iter().enumerate() {
            let id =
                ElementId(TRAY_GRID_IDS + u32::try_from(index).expect("grid index fits in u32"));
            let clip = grid.view.cut();
            let parent =
                builder.resolved(&grid.name, region(id, u32::MAX, grid.view.region(), None));
            for (index, (&(slot, pose), label)) in
                (self.tray.poses[grid.cards.clone()].iter().zip(&grid.labels)).enumerate()
            {
                // A screen viewer owns the picture while it also lists a card held in a tray.
                if self.in_box(usize::from(slot.0)) {
                    continue;
                }
                let pose = grid.pose_of(self.camera(), index, pose);
                let rect = self.grid_box(pose);
                let id = ElementId(u32::from(slot.0));
                let shown = builder.resolved(
                    label,
                    region(ElementId(TRAY_CARD_BOX_IDS + id.0), parent, rect, clip),
                );
                builder.shows(shown, id);
            }
        }
    }
}

/// A tray grid that scrolls sideways (`Table::tray_scroll`): its index, the rectangle on the
/// window its cards are seen through, how far down the window its lowest card reaches, both in
/// logical points, and its scroll offset and the most it may be, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrayScroll {
    pub grid: usize,
    pub region: Rect,
    pub bottom: f32,
    pub offset: f32,
    pub limit: f32,
}

fn region(id: ElementId, parent: u32, rect: Rect, clip: Option<Rect>) -> Resolved {
    let low = Vec2::new(rect.x, rect.y);
    let high = low + Vec2::new(rect.width, rect.height);
    Resolved {
        id,
        parent,
        role: Role::Region,
        name: NameRef::default(),
        place: Place::Layer,
        pose: None,
        corners: [
            low,
            Vec2::new(high.x, low.y),
            high,
            Vec2::new(low.x, high.y),
        ],
        depth: 0.0,
        opacity: 1.0,
        clip,
        interactive: false,
        state: StateBits(StateBits::PASSES),
        face: None,
        count: 0,
        annotations: Default::default(),
    }
}
