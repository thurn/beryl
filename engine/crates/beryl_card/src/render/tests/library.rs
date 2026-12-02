//! Cards found among several zones, and cards put into libraries in an order their owners
//! choose.

use crate::Types;
use crate::ability::Ability;
use crate::effect::build::{choose_cards, permanents, put_into_library};
use crate::effect::{Effect, LibraryPosition, Objects, Players};
use crate::filter::Filter;
use crate::ids::Zone;

use super::super::render_ability;

/// "Your library and graveyard", as one set.
const LIBRARY_AND_GRAVEYARD: Objects = Objects::CardsIn {
    players: &Players::You,
    zones: &[Zone::Library, Zone::Graveyard],
};

/// Terminus and Hallowed Burial: "Put all creatures on the bottom of their owners' libraries."
#[test]
fn creatures_put_on_the_bottom_in_their_owners_order_render_as_the_card_says() {
    const TERMINUS: Effect = put_into_library(
        permanents(Filter::Types(Types::CREATURE)),
        LibraryPosition::BottomAnyOrder,
    );
    assert_eq!(
        render_ability(&Ability::spell().effect(&TERMINUS)),
        "Put all creatures on the bottom of their owners' libraries."
    );
}

/// Doomsday's search: "Search your library and graveyard for five cards".
#[test]
fn a_search_of_two_zones_renders_as_the_card_says() {
    const SEARCH: Effect = choose_cards(Players::You, LIBRARY_AND_GRAVEYARD, 5);
    assert_eq!(
        render_ability(&Ability::spell().effect(&SEARCH)),
        "Search your library and graveyard for five cards."
    );
}
