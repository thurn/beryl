//! The desktop table of three to six players: the camera's required rectangle divided into one
//! region per player, in two rows. The viewer's region is in the bottom row, at its left, and
//! turn order runs clockwise on the screen from it: up the left, along the top row and back
//! along the bottom row. The top row's regions are `Turned`, as the opponent's half of the
//! two-player table is, and the bottom row's are `Upright`.
//!
//! - Three players: the viewer has the whole bottom row, and the two opponents share the top.
//! - Four players: two columns, the viewer's region bottom left.
//! - Five and six players: three columns in the top row. With five, the viewer's region takes
//!   two thirds of the bottom row.
//!
//! The viewer's region in a bottom row it shares is wider than the others in it, by the
//! profile's `viewer` share, since their life total has their step stops on either side.
//!
//! Each region takes the rows, piles, life total and pool written for the two-player table's
//! half it stands in (the viewer's for the bottom row, the opponent's for the top), squeezed
//! across the table into its own columns (`Region::squeeze`). An opponent's hand is a fan of
//! small card backs at the window's edge beside their region, as the phone draws the
//! opponent's hand in their strip. The stack, the prompts and the step banner keep their
//! places on the window: the columns leave the stack's column at the table's right free.

use glam::{Vec2, Vec3};
use kit_base::data::profiles::anchored::Grid;
use kit_base::geometry::Rect;
use vellum_protocol::protocol::Side;

use crate::table::{Camera, Layout, Orientation, PerSide, Region, Regions};

/// The sides of a table of `seats` players in each row, from left to right, each with its
/// share of its row's width against the others': the top row's, then the bottom row's. The
/// viewer's share in a bottom row they share is `viewer`.
fn rows(seats: usize, viewer: f32) -> [Vec<(u8, f32)>; 2] {
    match seats {
        3 => [vec![(1, 1.0), (2, 1.0)], vec![(0, 1.0)]],
        4 => [vec![(1, 1.0), (2, 1.0)], vec![(0, viewer), (3, 1.0)]],
        5 => [vec![(1, 1.0), (2, 1.0), (3, 1.0)], vec![(0, 2.0), (4, 1.0)]],
        _ => [
            vec![(1, 1.0), (2, 1.0), (3, 1.0)],
            vec![(0, viewer), (5, 1.0), (4, 1.0)],
        ],
    }
}

/// The regions of a table of `seats` players, from three to six, built from the two-player
/// table's `layout`, seen through `camera`.
pub(super) fn regions(layout: &Layout, grid: Grid, camera: &Camera, seats: usize) -> Regions {
    let [low, high] = layout.camera.required;
    let (left, right) = (low.x + grid.margin, high.x - grid.margin);
    // Each side's span across the table and whether it is in the top row.
    let mut spans = [(0.0, 0.0, false); crate::table::MAX_SIDES];
    for (row, top) in rows(seats, grid.viewer).iter().zip([true, false]) {
        // A row of several regions leaves the stack's column free.
        let end = if row.len() > 1 {
            right - grid.stack
        } else {
            right
        };
        let weights: f32 = row.iter().map(|(_, weight)| weight).sum();
        #[expect(clippy::cast_precision_loss, reason = "a few regions")]
        let room = end - left - grid.gap * (row.len() - 1) as f32;
        let mut x = left;
        for &(side, weight) in row {
            let width = room * weight / weights;
            spans[usize::from(side)] = (x, x + width, top);
            x += width + grid.gap;
        }
    }
    let you = layout.regions[Side::YOU];
    let opponent = layout.regions[Side::OPPONENT];
    PerSide::from_fn(seats, |side| {
        let (x, x_end, top) = spans[side.index()];
        let area = if top {
            Rect {
                x,
                y: 0.0,
                width: x_end - x,
                height: high.y,
            }
        } else {
            Rect {
                x,
                y: low.y,
                width: x_end - x,
                height: -low.y,
            }
        };
        let from = if top { opponent } else { you };
        let squeeze = area.width / (high.x - low.x);
        let offset = Vec2::new(area.x + area.width / 2.0, 0.0);
        let moved = |ndc: Vec2, across: &dyn Fn(f32) -> f32| {
            let point = camera.on_table(ndc);
            let screen = camera.to_screen(Vec3::new(across(point.x), point.y, 0.0));
            camera.window.size.ndc(screen.x, screen.y)
        };
        let across = |ndc: Vec2| moved(ndc, &|x| offset.x + x * squeeze);
        // A pile keeps its distance from the table's nearer edge, from the region's edge on
        // that side, so that piles of their full size neither overlap nor close in on the
        // life total and its step stops.
        let cornered = |ndc: Vec2| {
            moved(ndc, &|x| {
                if x < 0.0 {
                    area.x + (x - low.x)
                } else {
                    area.x + area.width - (high.x - x)
                }
            })
        };
        let mut region = Region {
            area,
            orientation: if top {
                Orientation::Turned
            } else {
                Orientation::Upright
            },
            scale: 1.0,
            squeeze,
            offset,
            piles: from.piles.map(cornered),
            pile_scale: from.pile_scale * grid.pile_scale,
            anchor: crate::table::PlayerAnchor {
                life: across(from.anchor.life),
                pool: across(from.anchor.pool),
            },
            hand: from.hand,
            fitted: None,
        };
        region.hand = if side == Side::YOU {
            your_hand(&region, camera)
        } else {
            opponent_hand(&region, (opponent, grid), camera)
        };
        region
    })
}

/// The viewer's hand stands at the middle of their region, and keeps inside it when the
/// region is one of several in the bottom row.
fn your_hand(region: &Region, camera: &Camera) -> crate::table::HandData {
    let mut hand = region.hand;
    let window = camera.window.size;
    let (left, right) = region.screen_edges(camera);
    hand.across = window.ndc(f32::midpoint(left, right), 0.0).x;
    if right < window.width {
        hand.clear_right = Some(right);
    }
    hand
}

/// An opponent's hand: card backs `grid.opponent_hand.height` of the window tall at the window's
/// edge beside their region, at the region's middle, spreading at most
/// `grid.opponent_hand.room` of the region's width. A region in the top row has them at the top
/// edge, as the two-player table's opponent has, and one in the bottom row at the bottom edge.
fn opponent_hand(
    region: &Region,
    (opponent, grid): (Region, Grid),
    camera: &Camera,
) -> crate::table::HandData {
    let mut hand = opponent.hand;
    let window = camera.window.size;
    let (left, right) = region.screen_edges(camera);
    let card = camera.data.card;
    let width = grid.opponent_hand.height * window.height * card.width / card.height;
    hand.height = grid.opponent_hand.height;
    hand.room = (right - left) * grid.opponent_hand.room / width;
    hand.across = window.ndc(f32::midpoint(left, right), 0.0).x;
    if !region.turned() {
        hand.edge = -hand.edge;
    }
    hand
}
