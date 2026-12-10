//! Tests of the formats' rules.

use super::*;

#[test]
fn each_getter_answers_for_every_format() {
    for format in [Format::CONSTRUCTED, Format::SHARED_DECK, Format::COMMANDER] {
        assert!(format.seats().contains(2));
        assert_eq!(format.teams(), Teams::None);
        assert_eq!(format.opening_hand(), 7);
        assert_eq!(format.maximum_hand(), 7);
        assert_eq!(format.lands_each_turn(), 1);
        assert_eq!(format.starting_player(), StartingPlayer::PlayOrDraw);
        assert_eq!(format.first_draw(2), FirstDraw::SkippedByStartingPlayer);
        assert_eq!(format.first_draw(3), FirstDraw::NobodySkips);
        assert_eq!(format.turn(), &TurnStep::ALL);
    }
    for format in [Format::CONSTRUCTED, Format::SHARED_DECK] {
        assert_eq!(format.starting_life(), 20);
        assert_eq!(
            format.losses(),
            Losses {
                life: 0,
                empty_library: true,
                poison: 10,
                commander_damage: None,
            }
        );
    }

    let constructed = Format::CONSTRUCTED;
    assert_eq!(constructed.zones(), ZoneRule::PerPlayer);
    assert_eq!(
        constructed.simultaneous_draws(),
        SimultaneousDraws::Together
    );
    assert_eq!(constructed.mulligan(), Mulligan::London);
    assert_eq!(
        constructed.decks(),
        &[DeckRole::Library, DeckRole::Sideboard]
    );
    assert_eq!(constructed.maximum_sideboard(), 15);
    assert_eq!(constructed.seats(), SeatRange { min: 2, max: 6 });

    let shared = Format::SHARED_DECK;
    assert_ne!(shared, constructed);
    assert_eq!(shared.zones(), ZoneRule::SharedLibraryAndGraveyard);
    assert_eq!(
        shared.simultaneous_draws(),
        SimultaneousDraws::OneAtATimeFromActivePlayer
    );
    assert_eq!(shared.mulligan(), Mulligan::LondonWithFreeRedraw);
    assert_eq!(shared.decks(), &[DeckRole::SharedLibrary]);
    assert_eq!(shared.maximum_sideboard(), 0);
    assert_eq!(shared.seats(), SeatRange { min: 2, max: 2 });

    let commander = Format::COMMANDER;
    assert_ne!(commander, constructed);
    assert_ne!(commander, shared);
    assert_eq!(commander.zones(), ZoneRule::PerPlayer);
    assert_eq!(commander.simultaneous_draws(), SimultaneousDraws::Together);
    assert_eq!(commander.mulligan(), Mulligan::London);
    assert_eq!(commander.starting_life(), 40);
    assert_eq!(commander.decks(), &[DeckRole::Commander, DeckRole::Library]);
    assert_eq!(commander.maximum_sideboard(), 0);
    assert_eq!(commander.seats(), SeatRange { min: 2, max: 6 });
    assert_eq!(
        commander.losses(),
        Losses {
            life: 0,
            empty_library: true,
            poison: 10,
            commander_damage: Some(21),
        }
    );
}
