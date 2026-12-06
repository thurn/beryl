use beryl_protocol::protocol::Side;
use glam::Vec2;
use kit_frame::frame::{Anchor, ElementId};

use super::super::scene::Table;
use super::{PILE_IDS, PileShown};

impl Table {
    /// Anchors a count to the centre of the top card, above its top edge on phone, or under the
    /// middle of its lowest edge for the opponent.
    #[must_use]
    pub fn pile_count_anchor(&self, index: usize, gap: f32) -> Option<(usize, Anchor)> {
        let (side, zone) = PileShown::of_index(index);
        let (count, mut corners) = self.pile(side, zone)?;
        let low = corners.into_iter().reduce(Vec2::min)?;
        let high = corners.into_iter().reduce(Vec2::max)?;
        let centre = corners[0]
            .midpoint(corners[2])
            .midpoint(corners[1].midpoint(corners[3]));
        let (point, align, offset) = match side {
            Some(Side::Opponent) => {
                corners.sort_unstable_by(|a, b| a.y.total_cmp(&b.y));
                let bottom = Vec2::new(f32::midpoint(corners[2].x, corners[3].x), corners[3].y);
                (bottom, Vec2::new(0.5, 0.0), Vec2::new(0.0, gap))
            }
            Some(Side::You) if self.layout().bands.is_some() => {
                // Phone puts the viewer's piles side by side with a 4 px gap, so a centred pill
                // overlaps the adjacent pile; place it above the pile instead.
                corners.sort_unstable_by(|a, b| a.y.total_cmp(&b.y));
                let top = Vec2::new(f32::midpoint(corners[0].x, corners[1].x), corners[0].y);
                (top, Vec2::new(0.5, 1.0), Vec2::new(0.0, -gap))
            }
            None if self.layout().fitted_piles.is_none() => {
                // Banded layouts put shared piles on the left and right edges of the window, so
                // the count stands over the pile's inner edge and reaches toward the middle. Which
                // edge a pile is on is read from where it is, not from its zone: the desktop puts
                // the graveyard on the right and the phone puts it on the left.
                let (x, ax) = if centre.x < self.camera().window.size.width / 2.0 {
                    (low.x, 0.0)
                } else {
                    (high.x, 1.0)
                };
                (Vec2::new(x, centre.y), Vec2::new(ax, 0.5), Vec2::ZERO)
            }
            _ => (centre, Vec2::splat(0.5), Vec2::ZERO),
        };
        let at = (point - low) / (high - low).max(Vec2::splat(f32::EPSILON));
        let id = ElementId(PILE_IDS + u32::try_from(index).ok()?);
        let anchor = Anchor::new(id, at, align, offset).clamped(self.camera().window.safe_rect());
        Some((count, anchor))
    }
}
