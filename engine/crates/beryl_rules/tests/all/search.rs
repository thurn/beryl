//! Searches and shuffles through test card abilities and the game's decisions.

use beryl_card::definition::Shape;
use beryl_card::effect::build::{
    draw, gain_life, if_then, if_you_do, may, search, sequence, shuffle, typecycling_search, you,
};
use beryl_card::{
    Ability, CardDef, Cost, Face, Filter, Found, ManaCost, ObjectAbility, Purpose, Subtype,
    TextWord, Types, Words,
};

use super::LAND;
use super::cast::{Game, ISLAND, index_of};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{Event, Reason};
use crate::facade::state::{Continuous, Duration, Zone, ZoneKey};
use crate::facade::{CardTable, Decklist, Opt, Profile, Scratch};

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

static CYCLER: CardDef = CardDef {
    name: "Test Cycler",
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::typecycling(
            ManaCost::generic(1),
            &typecycling_search(Filter::Subtype(Subtype::Plains)),
        )],
        ..Face::EMPTY
    }],
    ..DEVICE
};

static CARDS: CardTable = CardTable::new(&[&LAND, &ISLAND, &DEVICE, &CYCLER]);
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
        crate::facade::bitboard::Bitboard::single(island),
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
        assert_eq!(game.current().prompt.purpose, Purpose::MayShuffle);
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

#[test]
fn typecycling_discards_from_hand_and_searches_for_the_type_it_reads() {
    const DECK: &Decklist = &[
        (2, "Test Land"),
        (1, "Test Island"),
        (37, "Test Library Device"),
        (2, "Test Cycler"),
    ];
    for changed in [false, true] {
        let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
        game.x = Scratch::recording();
        let source = game.give(game.me, CYCLER.name, Zone::Hand);
        let permanent = game.give(game.me, CYCLER.name, Zone::Battlefield);
        let ability = ObjectAbility::own(0);
        let cycle = Opt::Activate {
            slot: source,
            ability,
        };
        assert!(index_of(&game.current(), cycle).is_none());
        // Leave one Plains and one Island in the library so each has a distinct choice.
        game.give(game.me, LAND.name, Zone::Battlefield);
        let plains = game.on_top(game.me, LAND.name);
        let island = game.on_top(game.me, ISLAND.name);
        assert!(
            index_of(
                &game.current(),
                Opt::Activate {
                    slot: permanent,
                    ability
                }
            )
            .is_none()
        );

        let (matching, other) = if changed {
            let change = TextWord::LandType(Subtype::Plains)
                .to(TextWord::LandType(Subtype::Island))
                .unwrap();
            let card = game.s.definition(source).record(&game.t).0;
            let effect = Continuous::Text(game.s.object_ref(source), change);
            game.s
                .start_effect(card, effect, Duration::Indefinite)
                .unwrap();
            (island, plains)
        } else {
            (plains, island)
        };

        game.pick(cycle);
        let activation_events: Vec<_> = game
            .x
            .events
            .drain()
            .filter(|event| matches!(event, Event::Reveal { .. } | Event::LibraryShuffled { .. }))
            .collect();
        assert_eq!(
            activation_events,
            [Event::Reveal {
                player: game.me,
                slot: source,
            }]
        );
        assert_eq!(game.s.graveyard(game.me), &[source]);
        assert_eq!(game.s.stack().len(), 1);
        game.pass_both();
        let choice = game.current();
        assert_eq!(choice.prompt.purpose, Purpose::Search);
        assert!(
            index_of(&choice, Opt::Object(matching)).is_some(),
            "changed={changed}, expected {matching:?}, excluded {other:?}: {choice:?}"
        );
        assert!(index_of(&choice, Opt::Object(other)).is_none());
        assert!(index_of(&choice, Opt::Done).is_some());
        game.pick(Opt::Object(matching));

        assert_eq!(
            game.s.zone(ZoneKey::Of(game.me, Zone::Hand)).sole(),
            Some(matching)
        );
        let events: Vec<_> = game
            .x
            .events
            .drain()
            .filter(|event| matches!(event, Event::Reveal { .. } | Event::LibraryShuffled { .. }))
            .collect();
        assert_eq!(
            events,
            [
                Event::Reveal {
                    player: game.me,
                    slot: matching
                },
                Event::LibraryShuffled { player: game.me },
            ]
        );
    }
}

#[test]
fn typecycling_and_ordinary_cycling_have_keyword_identity_and_text() {
    use beryl_card::Supertypes;
    use beryl_card::render::{render_ability, render_ability_read};

    const SEARCH: beryl_card::Effect =
        search(you(), Filter::Subtype(Subtype::Plains), Found::RevealToHand);
    const CASES: &[(&beryl_card::effect::build::TypecyclingSearch, &str)] = &[
        (
            &typecycling_search(Filter::Subtype(Subtype::Wizard)),
            "Wizardcycling {1}",
        ),
        (
            &typecycling_search(Filter::Types(Types::ARTIFACT)),
            "Artifactcycling {1}",
        ),
        (
            &typecycling_search(Filter::All(&[
                Filter::Supertypes(Supertypes::BASIC),
                Filter::Types(Types::LAND),
            ])),
            "Basic landcycling {1}",
        ),
        (
            &typecycling_search(Filter::All(&[
                Filter::Types(Types::ARTIFACT),
                Filter::Types(Types::LAND),
            ])),
            "Artifact landcycling {1}",
        ),
    ];

    let typecycling = &CYCLER.front().abilities[0];
    let mana = ManaCost::generic(1);
    let cycling = Ability::cycling(mana);
    let search = Ability::activated(Cost::of(mana, &[beryl_card::CostPart::DISCARD]))
        .in_zones(beryl_card::ZoneSet::of(Zone::Hand))
        .effect(&SEARCH);
    assert!(typecycling.is_cycling());
    assert!(cycling.is_cycling());
    assert!(!search.is_cycling());
    assert!(render_ability(&search).starts_with("{1}, Discard"));
    assert_eq!(render_ability(&cycling), "Cycling {1}");
    assert_eq!(
        render_ability(typecycling),
        "Plainscycling {1} ({1}, Discard this card: Search your library for a Plains card, \
         reveal it, put it into your hand, then shuffle.)"
    );
    let change = TextWord::LandType(Subtype::Plains)
        .to(TextWord::LandType(Subtype::Island))
        .unwrap();
    assert_eq!(
        render_ability_read(typecycling, &Words::NONE.changing(change)),
        "Islandcycling {1} ({1}, Discard this card: Search your library for an Island card, \
         reveal it, put it into your hand, then shuffle.)"
    );
    for &(search, keyword) in CASES {
        assert!(render_ability(&Ability::typecycling(mana, search)).starts_with(keyword));
    }
}

#[test]
fn search_with_dynamic_amount_256_on_two_card_library_completes_and_runs_next() {
    use beryl_card::{Amount, Effect};

    static HALF: Amount = Amount::Fixed(128);
    static SEARCH_THEN_LIFE: Effect = sequence(&[
        Effect::Search {
            player: you(),
            filter: Filter::Types(Types::LAND),
            count: Amount::Times(2, &HALF),
            found: Found::ToHand,
        },
        gain_life(you(), 1),
    ]);
    static ABILITY: Ability = Ability::activated(Cost::NONE).effect(&SEARCH_THEN_LIFE);

    let deck: &Decklist = &[(1, LAND.name), (1, ISLAND.name), (1, DEVICE.name)];
    let table = crate::facade::GameTable::new(
        beryl_kernel::format::Format::CONSTRUCTED,
        &CARDS,
        [deck, deck],
    )
    .unwrap();
    let mut state =
        crate::facade::State::<crate::facade::Large>::deal(&table, 1, Profile::EXACT).unwrap();
    let player = crate::facade::ids::Seat::P0;
    let mut scratch = Scratch::<crate::facade::Large>::recording();

    let source_slot = state
        .library(player)
        .iter()
        .copied()
        .find(|&slot| state.definition_name(&table, slot) == DEVICE.name)
        .expect("device in library");
    let source = state.object_ref(source_slot);
    crate::facade::zones::move_to_by(
        &mut crate::facade::game::Game::new(&mut state, &table, &mut scratch.events),
        player,
        source,
        Zone::Battlefield,
        Reason::Effect,
    )
    .unwrap();
    assert_eq!(state.library(player).len(), 2);
    let island = state
        .library(player)
        .iter()
        .copied()
        .find(|&slot| state.definition_name(&table, slot) == ISLAND.name)
        .expect("island in library");

    let mut seen = Vec::new();
    super::effects::resolve_large(&table, &mut state, &mut scratch, source, &ABILITY, |d| {
        seen.push(d.prompt);
        let want = if seen.len() == 1 {
            Opt::Object(island)
        } else {
            Opt::Done
        };
        (0..d.len())
            .map(|i| crate::facade::Choice(u16::try_from(i).unwrap()))
            .find(|&c| d.candidates.option(c) == Some(want))
    });

    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].purpose, Purpose::Search);
    assert_eq!(seen[0].most, 256);
    assert_eq!(
        state.zone(ZoneKey::Of(player, Zone::Hand)).sole(),
        Some(island)
    );
    assert_eq!(state.library(player).len(), 1);
    assert_eq!(state.player(player).life(), 21);
}

#[test]
fn search_256_across_full_256_card_library_finds_all_without_dropping_or_stalling() {
    use beryl_card::{Amount, Effect};

    static HALF: Amount = Amount::Fixed(128);
    static SEARCH_ALL_THEN_LIFE: Effect = sequence(&[
        Effect::Search {
            player: you(),
            filter: Filter::Types(Types::LAND),
            count: Amount::Times(2, &HALF),
            found: Found::IntoGraveyard,
        },
        Effect::GainLife {
            player: you(),
            amount: Amount::ThatMany,
        },
    ]);
    static ABILITY: Ability = Ability::activated(Cost::NONE).effect(&SEARCH_ALL_THEN_LIFE);

    let p0_deck: &Decklist = &[(255, LAND.name), (1, ISLAND.name)];
    let p1_deck: &Decklist = &[(1, DEVICE.name)];
    let table = crate::facade::GameTable::new(
        beryl_kernel::format::Format::CONSTRUCTED,
        &CARDS,
        [p0_deck, p1_deck],
    )
    .unwrap();
    let mut state =
        crate::facade::State::<crate::facade::Large>::deal(&table, 1, Profile::EXACT).unwrap();
    let player = crate::facade::ids::Seat::P0;
    let mut scratch = Scratch::<crate::facade::Large>::recording();

    let device_card = state
        .copiable(state.library(crate::facade::ids::Seat::P1)[0])
        .record(&table)
        .0;
    let source_slot = state
        .board()
        .place_token(player, device_card, beryl_card::FaceIx::FRONT, &[])
        .unwrap();
    let source = state.object_ref(source_slot);
    assert_eq!(state.library(player).len(), 256);

    let mut first_prompt = None;
    let mut picks = 0usize;
    super::effects::resolve_large(&table, &mut state, &mut scratch, source, &ABILITY, |d| {
        first_prompt.get_or_insert(d.prompt);
        picks += 1;
        (0..d.len())
            .map(|i| crate::facade::Choice(u16::try_from(i).unwrap()))
            .find(|&c| matches!(d.candidates.option(c), Some(Opt::Object(_))))
    });

    let first = first_prompt.expect("search asked");
    assert_eq!(first.purpose, Purpose::Search);
    assert_eq!(first.most, 256);
    assert_eq!(picks, 256);
    assert!(state.library(player).is_empty());
    assert_eq!(state.graveyard(player).len(), 256);
    assert_eq!(state.player(player).life(), 20 + 256);
}
