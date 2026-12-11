//! The selected layout profile and its regions in one window.

use glam::Vec2;
use kit_base::data::Card;
use kit_base::data::profiles::{PlayerSlot, ProfileData, Profiles, Region, Row, SlotName};
use kit_base::geometry::{Rect, Window};
use kit_base::tokens::size;
use kit_scene::{SizeClass, Slot};
use kit_space::arrange::Pile;
use kit_ui::widgets::screen::ScreenColumn;
use vellum_protocol::protocol::Side;

use crate::table::{
    Camera, Layout, Pager, PerSide, RegionFit, RowArea, ScreenProjection, TraySpace,
};

mod desktop;
mod grid;
pub mod landscape;
mod phone;
pub use kit_base::geometry::Band;
pub use phone::TableBands;

/// The layout selected for a window. A feature uses its slots and size class to fit its content.
#[derive(Clone, Copy, Debug)]
pub struct Profile<'a> {
    data: &'a ProfileData,
    fallback: &'a ProfileData,
    window: Window,
    region_fit: RegionFit,
    screen_projection: ScreenProjection,
    /// Where each player's life total and pool stand, and their region's edges, on a table of
    /// more than two players; none for two, whose places the profile's numbers give.
    seats: Option<&'a PerSide<Seat>>,
}

/// Where one player's life total and pool stand on a table of more than two players, in
/// normalized device coordinates, and the left and right edges of their region on the screen,
/// in logical points. The slots the profile places about a player resolve inside those edges.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seat {
    pub life: Vec2,
    pub pool: Vec2,
    pub edges: (f32, f32),
}

impl<'a> Profile<'a> {
    /// Selects the profile using logical points, independent of pixel density.
    #[must_use]
    pub fn for_window(profiles: &'a Profiles, window: Window) -> Self {
        let region_fit = RegionFit::default();
        Self {
            data: profiles.for_size(window.size),
            fallback: profiles.fallback(),
            window,
            region_fit,
            screen_projection: region_fit.screen(window),
            seats: None,
        }
    }

    /// Places the slots about each player in the regions `seats` gives, on a table of more
    /// than two players.
    #[must_use]
    pub fn with_seats(mut self, seats: Option<&'a PerSide<Seat>>) -> Self {
        self.seats = seats;
        self
    }

    #[must_use]
    pub fn data(self) -> &'a ProfileData {
        self.data
    }

    #[must_use]
    pub fn size_class(self) -> SizeClass {
        self.data.size_class
    }

    /// Supplies a policy for fitting the table's regions.
    #[must_use]
    pub fn with_region_fit(self, fit: RegionFit) -> Self {
        self.with_fitted_projection(fit, fit.screen(self.window))
    }

    /// Reuses the screen projection already fitted for this window.
    pub(crate) fn with_fitted_projection(
        mut self,
        fit: RegionFit,
        screen_projection: ScreenProjection,
    ) -> Self {
        self.region_fit = fit;
        self.screen_projection = screen_projection;
        self
    }

    /// The projection used by screen elements laid out in reference coordinates.
    #[must_use]
    pub fn screen_projection(self) -> ScreenProjection {
        self.screen_projection
    }

    /// Fits the table's containers for this window, for a game of two players.
    #[must_use]
    pub fn layout(self) -> Layout {
        self.seated_layout(2, Side::OPPONENT)
    }

    /// Fits the table's containers for this window, for a game of `seats` players. A profile
    /// with an opponents' badge strip (`ProfileData::badges`) shows a game of more than two
    /// players as the phone pager, with `focus` the opponent whose board the top half shows.
    /// A profile with a grid (`anchored::Grid`) divides the table among three to six players.
    /// On any other profile each further opponent's region is the second side's.
    #[must_use]
    pub fn seated_layout(self, seats: usize, focus: Side) -> Layout {
        if self.data.badges.is_none() {
            return self.regions_layout(seats);
        }
        let mut layout = self.regions_layout(2);
        if seats > layout.regions.len() {
            let opponent = layout.regions[Side::OPPONENT];
            let mut regions = PerSide::filled(seats, opponent);
            regions[Side::YOU] = layout.regions[Side::YOU];
            layout.regions = regions;
            if let Some(badges) = self.badges(seats) {
                for (side, badge) in badges.iter().skip(1) {
                    let centre =
                        Vec2::new(badge.x + badge.width / 2.0, badge.y + badge.height / 2.0);
                    layout.regions[side].anchor.life = self.window.size.ndc(centre.x, centre.y);
                }
                layout.pager = Some(Pager { focus, badges });
            }
        }
        layout
    }

    /// Where each opponent's badge stands in the phone pager's strip, in logical points, by
    /// side, for a game of `seats` players: one after another in turn order from the strip's
    /// `left`, each as wide as the strip's `width` or as the room left of its `right` allows,
    /// and centred on the opponent's strip. None for a profile with no badge strip.
    #[must_use]
    pub fn badges(self, seats: usize) -> Option<PerSide<Rect>> {
        let table = &self.data.table;
        let (sizes, strip) = (table.bands?, self.data.badges?);
        let (_, right) = phone::column(self.window, sizes);
        let left = self.window.safe_area.left + strip.left;
        let opponents = seats.saturating_sub(1).max(1) as f32;
        let room = right - strip.right - left;
        let width = ((room - strip.gap * (opponents - 1.0)) / opponents).min(strip.width);
        let band = phone::strip_with(self.window, Side::OPPONENT, (sizes, table.camera.card));
        let top = (band.middle() - strip.height / 2.0).max(self.window.safe_area.top);
        Some(PerSide::from_fn(seats, |side| {
            if side == Side::YOU {
                return Rect::default();
            }
            let index = (side.index() - 1) as f32;
            Rect {
                x: left + index * (width + strip.gap),
                y: top,
                width,
                height: strip.height,
            }
        }))
    }

    /// Fits the table's containers for this window with a region for each of `seats` players,
    /// without the phone pager.
    fn regions_layout(self, seats: usize) -> Layout {
        let table = &self.data.table;
        let mut layout = if let Some(banded) = table.banded {
            phone::layout(self.data, self.window, banded)
        } else {
            let anchored = table.anchored.as_ref().expect("validated anchored table");
            let mut layout = desktop::reference(self.data, anchored);
            let slide_below = desktop::hand_top(self.window, &layout);
            let hand = &mut layout.regions[Side::YOU].hand;
            hand.clear_right = Some(desktop::hand_right(self.window));
            hand.slide_below = Some(slide_below);
            let right = 2.0 * anchored.floating_row_right - 1.0;
            let clearance = (size::STEPS_WIDTH + 2.0 * size::POOL_GAP) / self.window.size.width;
            for region in layout.regions.as_mut_slice() {
                let player = &mut region.anchor;
                player.pool = Vec2::new(right.min(player.life.x - clearance), player.life.y);
            }
            if let Some(grid) = anchored.grid.filter(|_| seats > 2) {
                let camera = layout.fit(self.window);
                layout.regions = grid::regions(&layout, grid, &camera, seats);
            }
            layout
        };
        if layout.regions.len() < seats {
            let regions = layout.regions;
            layout.regions = crate::table::PerSide::from_fn(seats, |side| {
                regions[if side.index() < regions.len() {
                    side
                } else {
                    Side::OPPONENT
                }]
            });
        }
        layout.tray = self.fit_tray(layout.tray);
        self.region_fit.apply(self.data, self.window, &mut layout);
        layout
    }

    /// Builds an anchored table without fitting it to the window or the web stage.
    #[must_use]
    pub fn reference_layout(self) -> Option<Layout> {
        let anchored = self.data.table.anchored.as_ref()?;
        Some(desktop::reference(self.data, anchored))
    }

    /// Fits just the prompt tray, without projecting the table's cards and piles.
    #[must_use]
    pub fn tray(self) -> TraySpace {
        let table = &self.data.table;
        if let Some(anchored) = &table.anchored {
            return desktop::tray(
                anchored.tray,
                table.tray_tuning,
                table.camera.card,
                self.data.checks.target_points,
            );
        }
        phone::tray_in(
            (self.window, self.data),
            &self.bands().expect("validated banded table"),
            table.banded.expect("validated banded table"),
            table.bands.expect("validated banded table"),
            (
                table.tray_tuning,
                table.camera.card,
                self.data.checks.target_points,
            ),
        )
    }

    /// Fits the order row using its own tray, then the available anchored tray.
    #[must_use]
    pub fn order_tray(self) -> TraySpace {
        let table = &self.data.table;
        let fallback = &self.fallback.table;
        let tray = table
            .order_tray
            .or(table.anchored.as_ref().map(|anchored| anchored.tray))
            .map(|tray| (tray, table.tray_tuning))
            .or_else(|| {
                fallback
                    .anchored
                    .as_ref()
                    .map(|anchored| (anchored.tray, fallback.tray_tuning))
            });
        let Some((tray, tuning)) = tray else {
            return self.tray();
        };
        desktop::tray(
            tray,
            tuning,
            table.camera.card,
            self.data.checks.target_points,
        )
    }

    /// The regions of the table, if the profile supplies window bands.
    #[must_use]
    pub fn bands(self) -> Option<TableBands> {
        let table = &self.data.table;
        let sizes = table.bands?;
        let area = phone::battlefield_with(self.window, sizes, table.camera.card);
        let (camera, _) = phone::fit_camera(self.data, self.window, area);
        Some(phone::bands_with(
            &camera,
            sizes,
            table.creatures.y,
            table.others.y,
        ))
    }

    // Keep the tray's stage units while projecting its bounds into the fitted table. The
    // tray solver otherwise treats any letterboxing as part of the playable surface.
    fn fit_tray(self, mut tray: TraySpace) -> TraySpace {
        let Some((stage, _)) = self.fitted_stage() else {
            return tray;
        };
        let window = self.window.size;
        let fit = stage.height / window.height;
        let per_point = tray.stage_height / window.height;
        tray.y = tray.y * fit + stage.y * per_point;
        tray.height *= fit;
        tray.most *= fit;
        tray.least *= fit;
        tray.gap *= fit;
        tray.heading *= fit;
        if let crate::table::Across::Middle {
            half_most,
            stack_side,
        } = &mut tray.across
        {
            *half_most *= fit;
            *stack_side = *stack_side * fit + stage.x * per_point;
        }
        tray
    }

    /// The optional fitted stage from which desktop layout takes its size and margins.
    #[must_use]
    pub fn fitted_stage(self) -> Option<(Rect, f32)> {
        self.data.table.anchored.as_ref()?;
        let projection = self.screen_projection();
        let size = projection.stage_size?;
        Some((
            Rect {
                x: projection.origin.x,
                y: projection.origin.y,
                width: size.width * projection.scale,
                height: size.height * projection.scale,
            },
            projection.scale,
        ))
    }

    #[must_use]
    pub fn window(self) -> Window {
        self.window
    }

    /// The card's printed size and stacking (`card.json`), which the profile's camera carries.
    #[must_use]
    pub fn card(self) -> Card {
        self.data.table.camera.card
    }

    /// The scrolling column and action dock, when this profile supplies them.
    #[must_use]
    pub fn screen_column(self) -> Option<ScreenColumn> {
        Some(ScreenColumn {
            bounds: self.slot(SlotName::ScreenColumn)?.rect,
            metrics: self.data.screen?,
            target: self.data.checks.target_points,
        })
    }

    /// The centre used for static player slots.
    #[must_use]
    pub fn player_centre(self, side: Side) -> Vec2 {
        let window = self.window.size;
        if let Some(bands) = self.data.table.bands {
            return Vec2::new(
                window.width / 2.0,
                phone::strip_with(self.window, side, (bands, self.data.table.camera.card)).middle(),
            );
        }
        if let Some(seat) = self.seat(side) {
            return self.anchor_point(seat.life);
        }
        let anchored = self
            .data
            .table
            .anchored
            .as_ref()
            .expect("validated anchored table");
        self.anchor_point(anchored.players[profiled(side)].life)
    }

    /// `side`'s place on a table of more than two players.
    fn seat(self, side: Side) -> Option<Seat> {
        self.seats?.get(side).copied()
    }

    /// `bounds`, cut to the edges of `side`'s region on a table of more than two players.
    fn in_region(self, bounds: Rect, side: Side) -> Rect {
        let Some(Seat {
            edges: (left, right),
            ..
        }) = self.seat(side)
        else {
            return bounds;
        };
        let x = bounds.x.max(left);
        let end = (bounds.x + bounds.width).min(right).max(x);
        Rect {
            x,
            width: end - x,
            ..bounds
        }
    }

    /// The top left of the player's mana pool in logical points.
    #[must_use]
    pub fn pool_position(self, side: Side) -> Vec2 {
        self.data.table.anchored.as_ref().map_or_else(
            || {
                let offset = self
                    .data
                    .table
                    .banded
                    .map_or(Vec2::ZERO, |data| data.pool_offset);
                self.player_centre(side) + offset
            },
            |anchored| {
                let pool = self
                    .seat(side)
                    .map_or(anchored.players[profiled(side)].pool, |seat| seat.pool);
                self.anchor_point(pool)
            },
        )
    }

    fn anchor_point(self, ndc: Vec2) -> Vec2 {
        self.window.size.screen(ndc)
    }

    /// The span of the middle band that the shared piles leave free on a banded table, in logical
    /// points from the window's left: from the right edge of the shared piles' column to the
    /// right edge of the safe area. When both players share their piles, the phone stands the
    /// library, graveyard and exile in one column at the band's left end, so HUD furniture and
    /// prompt controls placed in that band must stand between these edges. `None` for a profile
    /// with no banded table.
    #[must_use]
    pub fn shared_pile_edges(self) -> Option<(f32, f32)> {
        let piles = self.data.table.banded?.shared_piles;
        let inset = self.window.safe_area;
        Some((
            inset.left + piles.left + piles.width / 2.0,
            self.window.size.width - inset.right,
        ))
    }

    /// Resolves a named slot in logical points, or `None` when this profile does not place it.
    /// An opponent's slot is resolved in the region of the opponent who sits next after the
    /// viewer; `player_slot` resolves one in any opponent's region.
    #[must_use]
    pub fn slot(self, name: SlotName) -> Option<Slot> {
        self.resolve_slot(name, Side::OPPONENT, || self.bands())
    }

    /// Resolves `side`'s own `slot` in logical points, relative to `side`'s region, or `None`
    /// when this profile does not place it.
    #[must_use]
    pub fn player_slot(self, slot: PlayerSlot, side: Side) -> Option<Slot> {
        let name = slot.name(side == Side::YOU);
        self.resolve_slot(name, side, || self.bands())
    }

    /// The line for one revealed companion, in logical points.
    #[must_use]
    pub fn companion(self, side: Side) -> Option<Rect> {
        Some(self.player_slot(PlayerSlot::Companion, side)?.rect)
    }

    /// The badge of a designation `side` holds, such as the monarch's, in logical points.
    #[must_use]
    pub fn designation(self, side: Side) -> Option<Rect> {
        Some(self.player_slot(PlayerSlot::Designation, side)?.rect)
    }

    /// Resolves a group of slots against the same fitted table.
    #[must_use]
    pub fn slots<const N: usize>(self, names: [SlotName; N]) -> [Option<Slot>; N] {
        let bands = std::cell::OnceCell::new();
        names.map(|name| {
            self.resolve_slot(name, Side::OPPONENT, || *bands.get_or_init(|| self.bands()))
        })
    }

    /// Resolves `name`, placing the slots that the profile places relative to an opponent's
    /// region (`Region::PlayerOpponent`, `BelowPlayerOpponent` and `OpponentStrip`) in
    /// `opponent`'s region.
    fn resolve_slot(
        self,
        name: SlotName,
        opponent: Side,
        bands: impl FnOnce() -> Option<TableBands>,
    ) -> Option<Slot> {
        let spec = *self.data.slots.get(&name)?;
        let bounds = if spec.region == Region::Window {
            Rect {
                width: self.window.size.width,
                height: self.window.size.height,
                ..Rect::default()
            }
        } else {
            Slot::safe_area(self.window)
        };
        let region = match spec.region {
            Region::SafeArea | Region::Window => bounds,
            Region::PlayerYou | Region::PlayerOpponent => {
                let side = if spec.region == Region::PlayerYou {
                    Side::YOU
                } else {
                    opponent
                };
                centred(self.in_region(bounds, side), self.player_centre(side))
            }
            Region::BelowPlayerOpponent => {
                let bottom = bounds.y + bounds.height;
                let top = self.player_centre(opponent).y.clamp(bounds.y, bottom);
                self.in_region(
                    Rect {
                        y: top,
                        height: bottom - top,
                        ..bounds
                    },
                    opponent,
                )
            }
            Region::AboveYourPiles => self.above_your_piles(bounds),
            Region::YourStrip | Region::OpponentStrip => {
                let sizes = self.data.table.bands.expect("validated slot region");
                let side = if spec.region == Region::YourStrip {
                    Side::YOU
                } else {
                    opponent
                };
                let strip =
                    phone::strip_with(self.window, side, (sizes, self.data.table.camera.card));
                let (left, right) = phone::column(self.window, sizes);
                Rect {
                    x: left,
                    y: strip.top,
                    width: right - left,
                    height: strip.height,
                }
            }
            region => {
                let bands = bands().expect("validated slot region");
                let band = match region {
                    Region::Middle => bands.middle,
                    Region::PromptArea => Band {
                        top: bands.middle.top,
                        height: bands.your_strip.bottom() - bands.middle.top,
                    },
                    Region::LogArea => Band {
                        top: bands.opponent_strip.bottom(),
                        height: bands.hand.top - bands.opponent_strip.bottom(),
                    },
                    Region::AboveViewerRows => Band {
                        top: bands.opponent_strip.top,
                        height: bands.your_creatures.top - bands.opponent_strip.top,
                    },
                    Region::PlayArea => Band {
                        top: bands.opponent_back.top,
                        height: bands.your_strip.top - bands.opponent_back.top,
                    },
                    Region::Catalog => Band {
                        top: bands.opponent_back.top,
                        height: bands.middle.bottom() - bands.opponent_back.top,
                    },
                    _ => unreachable!("unbanded region handled above"),
                };
                Rect {
                    x: bands.left,
                    y: band.top,
                    width: bands.right - bands.left,
                    height: band.height,
                }
            }
        };
        Some(Slot::fit(spec, region, bounds))
    }

    fn above_your_piles(self, bounds: Rect) -> Rect {
        let anchored = self
            .data
            .table
            .anchored
            .as_ref()
            .expect("validated slot region");
        let camera = Camera::fit(self.data.table.camera, self.window);
        let base = camera.on_table(anchored.piles.you.outer);
        let pose = Pile::bottom(camera.data.card, base, anchored.piles.you.scale, 0.0);
        let top = camera
            .card_corners(pose.transform())
            .into_iter()
            .map(|corner| corner.y)
            .fold(bounds.y + bounds.height, f32::min);
        let bottom = top.clamp(bounds.y, bounds.y + bounds.height);
        Rect {
            height: bottom - bounds.y,
            ..bounds
        }
    }
}

/// The profile's numbers for `side`'s region: its file places the viewer's region and one
/// opponent's, and every opponent's region reads the opponent's numbers.
fn profiled(side: Side) -> usize {
    usize::from(side != Side::YOU)
}

fn row(data: Row, centred: bool) -> RowArea {
    RowArea {
        y: data.y,
        left: data.left,
        right: data.right,
        // Centred rows (creatures) align on the table's middle line (x = 0, in line with the life
        // orbs) rather than the midpoint of [left, right], because `right` ends left of the stack
        // column. `Row::start` shifts the row inward only once it reaches either limit.
        centre: centred.then_some(0.0),
    }
}

// The largest box within the safe area whose centre remains at the original anchor.
fn centred(safe: Rect, centre: Vec2) -> Rect {
    let start = Vec2::new(safe.x, safe.y);
    let end = start + Vec2::new(safe.width, safe.height);
    let centre = centre.clamp(start, end);
    let half = (centre - start).min(end - centre);
    Rect {
        x: centre.x - half.x,
        y: centre.y - half.y,
        width: 2.0 * half.x,
        height: 2.0 * half.y,
    }
}
