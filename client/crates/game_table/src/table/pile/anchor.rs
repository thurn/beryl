use glam::Vec2;
use kit_frame::frame::{Anchor, ElementId};
use vellum_protocol::protocol::ZoneName;

use super::super::scene::Table;
use super::{PILE_IDS, PileShown};

impl Table {
    /// Anchors a count to the centre of the top card, above its top edge on phone, or under the
    /// middle of its lowest edge for a pile in a turned region.
    #[must_use]
    pub fn pile_count_anchor(&self, index: usize, gap: f32) -> Option<(usize, Anchor)> {
        let (side, zone) = PileShown::of_index(index);
        let (count, mut corners) = self.pile(side, zone)?;
        let low = corners.into_iter().reduce(Vec2::min)?;
        let high = corners.into_iter().reduce(Vec2::max)?;
        let centre = corners[0]
            .midpoint(corners[2])
            .midpoint(corners[1].midpoint(corners[3]));
        let turned = side.is_some_and(|side| self.layout().region(side).turned());
        let (point, align, offset) = match side {
            Some(_) if turned => {
                corners.sort_unstable_by(|a, b| a.y.total_cmp(&b.y));
                let bottom = Vec2::new(f32::midpoint(corners[2].x, corners[3].x), corners[3].y);
                (bottom, Vec2::new(0.5, 0.0), Vec2::new(0.0, gap))
            }
            Some(_) if self.layout().bands.is_some() => {
                // Phone puts the viewer's piles side by side with a 4 px gap, so a centred pill
                // overlaps the adjacent pile; place it above the pile instead.
                corners.sort_unstable_by(|a, b| a.y.total_cmp(&b.y));
                let top = Vec2::new(f32::midpoint(corners[0].x, corners[1].x), corners[0].y);
                (top, Vec2::new(0.5, 1.0), Vec2::new(0.0, -gap))
            }
            None if self.layout().fitted_piles.is_none() => {
                if self.layout().bands.is_some() {
                    // Phone stacks the shared piles on the left edge with a prompt beside them,
                    // so place Library's count below and other shared pile counts above.
                    corners.sort_unstable_by(|a, b| a.y.total_cmp(&b.y));
                    if zone == ZoneName::Library {
                        let bottom =
                            Vec2::new(f32::midpoint(corners[2].x, corners[3].x), corners[3].y);
                        (bottom, Vec2::new(0.5, 0.0), Vec2::new(0.0, gap))
                    } else {
                        let top =
                            Vec2::new(f32::midpoint(corners[0].x, corners[1].x), corners[0].y);
                        (top, Vec2::new(0.5, 1.0), Vec2::new(0.0, -gap))
                    }
                } else {
                    // Desktop puts shared piles on the left or right edge of the window, so
                    // place the count just outside the pile's inner edge, clear of the pile.
                    let (x, ax, dx) = if centre.x < self.camera().window.size.width / 2.0 {
                        (high.x, 0.0, gap)
                    } else {
                        (low.x, 1.0, -gap)
                    };
                    (
                        Vec2::new(x, centre.y),
                        Vec2::new(ax, 0.5),
                        Vec2::new(dx, 0.0),
                    )
                }
            }
            _ => (centre, Vec2::splat(0.5), Vec2::ZERO),
        };
        let at = (point - low) / (high - low).max(Vec2::splat(f32::EPSILON));
        let id = ElementId(PILE_IDS + u32::try_from(index).ok()?);
        let anchor = Anchor::new(id, at, align, offset).clamped(self.camera().window.safe_rect());
        Some((count, anchor))
    }
}
