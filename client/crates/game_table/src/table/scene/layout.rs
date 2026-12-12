//! Building the table and refitting its layout when the window changes.

use std::sync::Arc;

use kit_base::data::Data;
use kit_frame::frame::OBJECTS;
use vellum_protocol::protocol::{PlayerView, Side};

use super::{Fights, Objects, Placed, RowFits, Scroll, Shown, Table, TrayMotion, scroll};
use crate::profiles::{Profile, Seat};
use crate::table::scry_glow::ScryGlow;
use crate::table::{Camera, Focus, Layout, RegionFit, Window};

impl Table {
    #[must_use]
    pub fn new(data: Arc<Data>, window: Window) -> Self {
        Self::with_region_fit(data, window, RegionFit::default())
    }

    /// Creates a table whose regions can be fitted by the caller's policy.
    #[must_use]
    pub fn with_region_fit(data: Arc<Data>, window: Window, fit: RegionFit) -> Self {
        let window = data.profiles.resolve_window(window);
        let profile = Profile::for_window(&data.profiles, window).with_region_fit(fit);
        let layout = profile.seated_layout(2, Side::OPPONENT);
        let screen_projection = profile.screen_projection();
        let camera = layout.fit(window);
        Self {
            data,
            places: seats_of(&layout, &camera),
            layout,
            screen_projection,
            row_fits: RowFits::new(&layout, &camera),
            camera,
            reduce_motion: false,
            scroll: Scroll::default(),
            slide: scroll::Slide::default(),
            objects: Objects::default(),
            placed: Placed::default(),
            revealed: Vec::new(),
            fights: Fights::with_capacity(OBJECTS),
            held: None,
            scry_glow: ScryGlow::default(),
            tray: TrayMotion::new(),
            shown: Shown::default(),
            prompt_covers: false,
            tray_opens: super::super::tray::TrayOpens::Closed,
            cover: crate::table::PromptCover::default(),
            hand_away: false,
            seats: 2,
            focus: Focus::default(),
        }
    }

    /// How many players the game the table shows seats.
    #[must_use]
    pub fn seats(&self) -> usize {
        self.seats
    }

    /// The opponent the phone pager shows, and whether the player chose them by hand.
    #[must_use]
    pub fn focus(&self) -> Focus {
        self.focus
    }

    /// Takes the number of players `view` seats and follows the game from `before` to `view`
    /// with the pager's focus (`Focus::follow`). Returns whether the layout must be fitted
    /// again (`resize`) for a new number of seats or a new focus.
    pub fn follow(&mut self, before: Option<&PlayerView>, view: &PlayerView) -> bool {
        let seats = view.players.sides().count();
        let reseated = seats != self.seats;
        self.seats = seats;
        let moved = seats > 2 && self.focus.follow(before, view);
        reseated || (moved && self.layout.pager.is_some())
    }

    /// Focuses the pager on `side` by hand, in turn `turn`. Returns whether the layout must be
    /// fitted again (`resize`).
    pub fn choose_focus(&mut self, side: Side, turn: u16) -> bool {
        self.focus.choose(side, turn) && self.layout.pager.is_some()
    }

    /// The selected profile before its table geometry is fitted.
    #[must_use]
    pub fn profile(&self) -> Profile<'_> {
        Profile::for_window(&self.data.profiles, self.camera.window)
            .with_fitted_projection(self.layout.region_fit, self.screen_projection)
            .with_seats(self.places.as_ref())
    }

    /// Lays the table out again for `seats` players, if it seated another number, and places
    /// `view`'s objects. Returns whether it did.
    pub fn seat(&mut self, seats: usize, view: Option<&PlayerView>) -> bool {
        if seats == self.seats {
            return false;
        }
        self.seats = seats;
        self.resize(self.camera.window, view);
        true
    }

    /// Fits the camera to a window of a new shape, in the layout that shape takes, and
    /// recomputes every resting place.
    pub fn resize(&mut self, window: Window, view: Option<&PlayerView>) {
        let window = self.data.profiles.resolve_window(window);
        let profile = Profile::for_window(&self.data.profiles, window)
            .with_region_fit(self.layout.region_fit);
        let shape = self.layout.shape;
        self.screen_projection = profile.screen_projection();
        self.layout = profile.seated_layout(self.seats, self.focus.side);
        self.layout.shape = shape;
        if self.hand_away {
            // The stage fills the height of the window, so two normalized device units span
            // its full height in stage points.
            self.layout.regions[Side::YOU].hand.edge -=
                2.0 * self.layout.style.hand_away / self.layout.tray.stage_height;
        }
        self.camera = self.layout.fit(window);
        self.places = seats_of(&self.layout, &self.camera);
        self.row_fits = RowFits::new(&self.layout, &self.camera);
        if let Some(view) = view {
            self.apply(view);
        }
    }
}

/// Where each player's life total and pool stand, and their region's edges on the screen, on a
/// table of more than two players; none for two, whose places the profile's numbers give, and
/// none for the phone pager, whose opponents share one region.
fn seats_of(layout: &Layout, camera: &Camera) -> Option<crate::table::PerSide<Seat>> {
    let regions = &layout.regions;
    (regions.len() > 2 && layout.pager.is_none()).then(|| {
        crate::table::PerSide::from_fn(regions.len(), |side| {
            let region = &regions[side];
            Seat {
                life: region.anchor.life,
                pool: region.anchor.pool,
                edges: region.screen_edges(camera),
            }
        })
    })
}
