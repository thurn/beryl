//! The desktop table of more than two players divides the table into one region per player.

use game_table::profiles::Profile;
use game_table::table::Orientation;
use kit_base::data::profiles::SizeClass;
use vellum_protocol::protocol::Side;

/// At four players the desktop table is a two-by-two grid with turn order running clockwise
/// on the screen from the viewer at the bottom left: the next player top left and turned to
/// face the viewer, the one after top right, and the last bottom right and upright, as the
/// viewer's own region is. Each player's life total stands in their own quarter of the window.
#[test]
fn four_players_sit_in_a_grid_clockwise_from_the_viewer() {
    let data = crate::test_data::data();
    let profiles = &data.profiles;
    let desktop = profiles.for_size_class(SizeClass::Regular);
    let window = desktop.usual_window();
    let layout = Profile::for_window(profiles, window).seated_layout(4, Side::OPPONENT);
    let regions = &layout.regions;
    assert_eq!(regions.len(), 4);
    // Where each side's region and life total stand: left or right of the middle, and in the
    // top or bottom row.
    for (side, left, top) in [
        (Side::YOU, true, false),
        (Side::new(1), true, true),
        (Side::new(2), false, true),
        (Side::new(3), false, false),
    ] {
        let region = regions[side];
        let middle = region.area.x + region.area.width / 2.0;
        assert_eq!(middle < 0.0, left, "{side:?}'s region is on the wrong side");
        assert_eq!(
            region.area.y >= 0.0,
            top,
            "{side:?}'s region is in the wrong row"
        );
        let expected = if top {
            Orientation::Turned
        } else {
            Orientation::Upright
        };
        assert_eq!(region.orientation, expected, "{side:?}");
        let life = window.size.screen(region.anchor.life);
        assert_eq!(
            life.x < window.size.width / 2.0,
            left,
            "{side:?}'s life total"
        );
        assert_eq!(
            life.y < window.size.height / 2.0,
            top,
            "{side:?}'s life total"
        );
    }
    // The regions side by side do not overlap.
    let [bottom_left, bottom_right] = [regions[Side::YOU], regions[Side::new(3)]];
    assert!(bottom_left.area.x + bottom_left.area.width < bottom_right.area.x);
}
