//! Searches and shuffles through test card abilities and the game's decisions.

use beryl_card::definition::Shape;
use beryl_card::effect::build::{
    draw, gain_life, if_then, if_you_do, may, search, sequence, shuffle, you,
};
use beryl_card::{Ability, CardDef, Cost, Face, Filter, Found, ObjectAbility, Purpose, Types};

use super::LAND;
use super::cast::{Game, ISLAND};
use crate::ids::Slot;
use crate::replacement::event::{Event, Reason};
use crate::state::{Zone, ZoneKey};
use crate::{CardTable, Decklist, Opt, Profile, Scratch};

static DEVICE: CardDef = CardDef {
    name: "Test Library Device",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::activated(Cost::NONE).effect(&search(
                you(),
                Filter::Any,
                Found::IntoGraveyard,
            )),
            Ability::activated(Cost::NONE).effect(&search(
                you(),
                Filter::Any,
                Found::OnTopAfterShuffle,
            )),
            Ability::activated(Cost::NONE).effect(&search(
                you(),
                Filter::Types(Types::ARTIFACT),
                Found::OnTopAfterShuffle,
            )),
            Ability::activated(Cost::NONE).effect(&sequence(&[
                may(you(), &shuffle(you())),
                if_then(if_you_do(), &gain_life(you(), 1)),
            ])),
            Ability::activated(Cost::NONE).effect(&draw(you(), 1)),
        ],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &ISLAND, &DEVICE]);
const DECK: &Decklist = &[
    (39, "Test Land"),
    (1, "Test Island"),
    (2, "Test Library Device"),
];

fn game() -> (Game, Slot) {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let source = game.give(game.me, DEVICE.name, Zone::Battlefield);
    game.x = Scratch::recording();
    (game, source)
}

fn activate(game: &mut Game, slot: Slot, index: u8) {
    game.pick(Opt::Activate {
        slot,
        ability: ObjectAbility::own(index),
    });
    game.pass_both();
}

#[test]
fn search_moves_the_selected_card_to_the_graveyard_before_shuffling() {
    let (mut game, source) = game();
    let island = game.on_top(game.me, ISLAND.name);
    let count = game.s.library(game.me).len();
    activate(&mut game, source, 0);
    assert_eq!(game.current().prompt.purpose, Purpose::Search);
    game.pick_object(island);

    assert_eq!(game.s.graveyard(game.me), &[island]);
    assert_eq!(game.s.library(game.me).len(), count - 1);
    let events: Vec<_> = game
        .x
        .events
        .drain()
        .filter(|event| {
            matches!(
                event,
                Event::ZoneChange { .. } | Event::LibraryShuffled { .. } | Event::Reveal { .. }
            )
        })
        .collect();
    assert!(matches!(
        events.as_slice(),
        [
            Event::ZoneChange { object, from: Zone::Library, to: Zone::Graveyard, reason: Reason::Effect, .. },
            Event::LibraryShuffled { player },
        ] if object.slot == island && *player == game.me
    ));
}

#[test]
fn search_after_shuffle_keeps_the_next_draw_known_only_to_the_searcher() {
    let (mut game, source) = game();
    let island = game.on_top(game.me, ISLAND.name);
    let land = game.on_top(game.me, LAND.name);
    // The opponent knew a card before the shuffle. They cannot track even a selected card.
    game.s.look(
        &mut game.x.events,
        game.them,
        crate::bitboard::Bitboard::single(island),
    );
    let count = game.s.library(game.me).len();
    activate(&mut game, source, 1);
    game.pick_object(island);

    let library = game.s.library(game.me);
    assert_eq!(library.len(), count);
    let &top = library.last().unwrap();
    assert_eq!(game.s.definition_name(&game.t, top), ISLAND.name);
    assert!(game.s.knows(game.me, top));
    assert!(!game.s.knows(game.them, top));
    assert!(
        library[..count - 1]
            .iter()
            .all(|&slot| !game.s.knows(game.me, slot))
    );
    assert!(!game.s.knows(game.them, land));
    let events: Vec<_> = game
        .x
        .events
        .drain()
        .filter(|event| {
            matches!(
                event,
                Event::LibraryShuffled { .. }
                    | Event::LibraryCardPlacedOnTop { .. }
                    | Event::Reveal { .. }
            )
        })
        .collect();
    assert!(matches!(
        events.as_slice(),
        [Event::LibraryShuffled { player }, Event::LibraryCardPlacedOnTop { player: who, slot }]
            if *player == game.me && *who == game.me && *slot == top
    ));

    activate(&mut game, source, 4);
    let hand = game.s.zone(ZoneKey::Of(game.me, Zone::Hand));
    assert_eq!(hand.sole(), Some(top));
    assert_eq!(game.s.definition_name(&game.t, top), ISLAND.name);
}

#[test]
fn search_that_declines_to_find_a_card_still_shuffles() {
    let (mut game, source) = game();
    let known = game.on_top(game.me, ISLAND.name);
    let old = game.s.object_ref(known);
    activate(&mut game, source, 2);
    game.pick(Opt::Done);
    assert!(!game.s.is_current(old));
    assert!(
        game.s
            .library(game.me)
            .iter()
            .all(|&slot| !game.s.knows(game.me, slot))
    );
    let events: Vec<_> = game
        .x
        .events
        .drain()
        .filter(|event| {
            matches!(
                event,
                Event::LibraryShuffled { .. } | Event::LibraryCardPlacedOnTop { .. }
            )
        })
        .collect();
    assert_eq!(events, [Event::LibraryShuffled { player: game.me }]);
}

#[test]
fn plain_shuffle_is_applied_only_when_the_player_accepts() {
    for (answer, shuffled) in [(Opt::No, false), (Opt::Yes, true)] {
        let (mut game, source) = game();
        let before = game.s.library(game.me).to_vec();
        let old = game.s.object_ref(*before.last().unwrap());
        let opponent = game.s.library(game.them).to_vec();
        activate(&mut game, source, 3);
        assert_eq!(game.current().prompt.purpose, Purpose::May);
        game.pick(answer);
        assert_eq!(game.s.is_current(old), !shuffled);
        assert_eq!(game.s.library(game.me).len(), before.len());
        if !shuffled {
            assert_eq!(game.s.library(game.me), before);
        }
        assert_eq!(game.s.library(game.them), opponent);
        assert_eq!(game.s.player(game.me).life(), 20 + i16::from(shuffled));
        let events = game
            .x
            .events
            .drain()
            .filter(|event| {
                matches!(
                    event, Event::LibraryShuffled { player } if *player == game.me
                )
            })
            .count();
        assert_eq!(events, usize::from(shuffled));
    }
}

#[test]
fn library_search_and_shuffle_render_their_oracle_clauses() {
    let rendered = beryl_card::render::render(&DEVICE);
    for expected in [
        "Search your library for a card, put that card into your graveyard, then shuffle.",
        "Search your library for a card, then shuffle and put that card on top.",
        "You may shuffle.",
    ] {
        assert!(rendered.contains(expected), "{rendered}");
    }
}
