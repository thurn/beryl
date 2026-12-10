//! The four Commander test-bed decks (`commander-adeline`, `commander-urza`, `commander-reki`
//! and `commander-griselbrand`) dealt together in one four-seat game. The rules library's own
//! multiplayer tests cannot load real cards, so this one lives beside the card registry.

use vellum_card_names::decks::{COMMANDER_DECKS, named};
use vellum_cards::CARDS;
use vellum_engine::ids::LargeCardIx;
use vellum_engine::{Format, GameTable, Large, Profile, State, Zone, ZoneKey};

/// Every seat holds its own deck's 99 cards in library and hand, and its commander in the
/// command zone (CR 903.6 and 903.8).
#[test]
fn a_four_seat_game_deals_all_four_decks_with_commanders_in_the_command_zone() {
    let decks: Vec<_> = COMMANDER_DECKS
        .iter()
        .map(|&key| named(key).unwrap())
        .collect();
    let lists: Vec<&[(u8, &str)]> = decks.iter().map(|deck| deck.list).collect();
    let leaders: Vec<[(u8, &str); 1]> = decks
        .iter()
        .map(|deck| [(1, deck.commander.unwrap())])
        .collect();
    let leader_lists: Vec<&[(u8, &str)]> = leaders.iter().map(<[_; 1]>::as_slice).collect();
    let t =
        GameTable::with_commanders(Format::COMMANDER, &CARDS, &lists, &leader_lists, &[]).unwrap();
    assert_eq!(t.seats(), 4);
    let s = State::<Large>::deal(&t, 1, Profile::EXACT).unwrap();
    for (seat, deck) in s.seated().in_seat_order().zip(&decks) {
        let commander = t
            .index_named::<LargeCardIx>(deck.commander.unwrap())
            .unwrap();
        assert_eq!(
            t.commander::<LargeCardIx>(seat).collect::<Vec<_>>(),
            [commander]
        );
        assert_eq!(t.deck_len(seat), 99);
        let hand = s.zone(ZoneKey::Of(seat, Zone::Hand)).count() as usize;
        assert_eq!(s.library(seat).len() + hand, 99);
        assert_eq!((s.command_zone() & s.commanders_of(seat)).count(), 1);
        assert_eq!(s.player(seat).life(), 40);
    }
}
