//! An element of the present frame as the test driver's `find` reports it.

use vellum_protocol::protocol::ZoneName;

use game_table::table::Place as GamePlace;
use kit_frame::frame::{Place, Role, StateBits};
use kit_ui::input::Rect;

/// An element as `find` found it in the present frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    /// Its index in the frame's resolved elements.
    pub index: u32,
    pub role: Role,
    pub name: String,
    pub place: Place,
    pub rect: Rect,
    pub interactive: bool,
    pub state: StateBits,
}

impl Element {
    /// The zone a card is in; `None` for an element of the flat layer or a face in the Revealed
    /// Cards pile.
    #[must_use]
    pub fn zone(&self) -> Option<ZoneName> {
        match GamePlace::in_frame(self.place)? {
            GamePlace::Card { zone, .. } | GamePlace::SharedPile(zone) => Some(zone),
            GamePlace::Layer | GamePlace::Revealed => None,
        }
    }

    /// Its bounding box on screen, in logical points.
    #[must_use]
    pub fn rect(&self) -> Rect {
        self.rect
    }

    #[must_use]
    pub fn states(&self) -> StateBits {
        self.state
    }
}
