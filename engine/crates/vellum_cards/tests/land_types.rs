//! Land subtypes as seen by effects that inspect cards outside the battlefield.

use vellum_cards::{CARDS, names};
use vellum_engine::card::Subtype;
use vellum_scenario::Live;
use vellum_scenario::prelude::{ME, P0, Scenario};

#[test]
fn yavimaya_adds_forest_only_on_the_battlefield() {
    let scenario = Scenario::new("Yavimaya and Plains in several zones")
        .battlefield(P0, &[names::YAVIMAYA_CRADLE_OF_GROWTH, names::PLAINS])
        .graveyard(
            P0,
            &[
                names::YAVIMAYA_CRADLE_OF_GROWTH,
                names::PLAINS,
                names::FOREST,
            ],
        )
        .library(
            P0,
            &[
                names::YAVIMAYA_CRADLE_OF_GROWTH,
                names::PLAINS,
                names::FOREST,
            ],
        )
        .hand(P0, &[names::ISLAND]);
    let mut game = Live::new(&CARDS, &scenario).unwrap();
    game.position(ME.plays(names::ISLAND)).unwrap();

    let state = game.state();
    for &slot in state.battlefield() {
        assert!(state.has_subtype(game.table(), slot, Subtype::Forest));
    }
    for &slot in state.graveyard(P0).iter().chain(state.library(P0)) {
        assert_eq!(
            state.has_subtype(game.table(), slot, Subtype::Forest),
            game.name(slot) == names::FOREST,
            "{} in {:?}",
            game.name(slot),
            state.object(slot).zone(),
        );
    }
}
