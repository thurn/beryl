//! The heads-up display of the game screen: the players' life totals and details, the steps
//! of the turn, the notices `announce` steps show, the step banner and the game log.

pub mod anchors;
pub mod avatar_glow;
pub mod badges;
pub mod banner;
pub mod companion;
pub mod counts;
pub mod emblems;
pub mod full_control;
mod input;
pub use input::HudIn;
pub mod inspector;
pub mod log;
pub mod notices;
pub mod orb_marks;
pub mod phase;
pub mod piles;
pub mod placement_scene;
pub use counts::players;
pub mod steps;
pub mod viewer;

/// A feature whose elements are placed as floats, outside the screen layout.
pub trait FloatFeature: kit_scene::Feature {
    fn floats() -> impl Iterator<Item = kit_ui::element::FloatId>;
}

/// The cards the table's furniture shows at full size: revealed companions and the cards of
/// the designation badges' tips.
pub fn furniture_faces(input: &HudIn<'_>) -> impl Iterator<Item = kit_ui::input::FaceId> {
    companion::faces(input).chain(badges::faces(input))
}
