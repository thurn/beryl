//! The cards a reveal puts into hand and where the remaining cards go.

use super::{find, pick, resolving};
use crate::facade::bitboard::Bitboard;
use crate::facade::card::{Purpose, Types};
use crate::facade::decision::Candidates;
use crate::facade::game::Game;
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::zone::Place;
use crate::facade::zones::library;
use crate::facade::{CardTable, Decision, GameTable, Opt, Profile, Scratch, Seat, State};
use vellum_kernel::format::Format;
use vellum_kernel::two_player::TwoPlayerSeat as _;

const REVEAL_DECK: &crate::facade::Decklist = &[
    (3, "Test Creature"),
    (1, "Test Other Creature"),
    (1, "Test Artifact Creature"),
    (1, "Test Artifact"),
    (2, "Test Land"),
    (2, "Test Instant"),
];

static REVEAL_CARDS: CardTable = CardTable::new(&[
    &vellum_card::card(
        "Test Creature",
        &[vellum_card::Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::CREATURE)],
    ),
    &vellum_card::card(
        "Test Other Creature",
        &[vellum_card::Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::CREATURE)],
    ),
    &vellum_card::card(
        "Test Artifact Creature",
        &[vellum_card::Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::ARTIFACT.union(Types::CREATURE))],
    ),
    &vellum_card::card(
        "Test Artifact",
        &[vellum_card::Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::ARTIFACT)],
    ),
    &vellum_card::card("Test Land", &[vellum_card::Face::EMPTY.types(Types::LAND)]),
    &vellum_card::card(
        "Test Instant",
        &[vellum_card::Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::INSTANT)],
    ),
    &vellum_card::card(
        "Test Unrevealed Land",
        &[vellum_card::Face::EMPTY.types(Types::LAND)],
    ),
]);

fn offers(d: &Decision, option: Opt) -> bool {
    let Candidates::Options(options) = &d.candidates else {
        panic!("{d:?} offers no options");
    };
    options.as_slice().contains(&option)
}

#[test]
fn a_reveal_can_take_one_card_for_each_distinct_type() {
    use vellum_card::{LibraryOrder, LibraryRest, Taken};

    let deck: Vec<_> = REVEAL_DECK
        .iter()
        .copied()
        .chain([(1, "Test Unrevealed Land")])
        .collect();
    let table = GameTable::new(Format::CONSTRUCTED, &REVEAL_CARDS, [&deck, &deck]).unwrap();
    let mut state = State::new(&table, 1, Profile::EXACT).unwrap();
    let mut scratch = Scratch::recording();
    let player = Seat::P0;
    let below = find(&state, &table, player, "Test Unrevealed Land");
    let source = state.object_ref(below);
    library::put_into(
        &mut Game::new(&mut state, &table, &mut scratch.events),
        player,
        source,
        Place::Bottom,
    )
    .unwrap();
    let original = state;
    let run = |state: &mut State, answers: &[u8]| {
        resolving(
            &table,
            state,
            &mut Scratch::recording(),
            source,
            answers,
            |game, resolution| {
                library::dig(
                    game,
                    resolution,
                    player,
                    10,
                    Taken::OneOfEachType,
                    0,
                    false,
                    LibraryRest::Bottom(LibraryOrder::Random),
                )
            },
        )
    };
    let (_, first) = run(&mut state, &[]);
    let first = first.unwrap();
    assert_eq!(first.prompt.purpose, Purpose::TakeByType);
    assert_eq!(first.prompt.count, 10);
    assert_eq!(first.prompt.most, 4);
    assert!(library::top(&state, player, 10).all(|slot| state.knows(player.opponent(), slot)));
    assert!(!state.knows(player.opponent(), below));

    let creature = find(&state, &table, player, "Test Other Creature");
    let other = find(&state, &table, player, "Test Creature");
    let artifact = find(&state, &table, player, "Test Artifact");
    let both = find(&state, &table, player, "Test Artifact Creature");
    let (_, second) = run(&mut { original }, &[pick(&first, Opt::Object(creature))]);
    let second = second.unwrap();
    assert!(!offers(&second, Opt::Object(other)));
    assert!(offers(&second, Opt::Object(both)));

    for (a, b, c) in [
        (creature, both, artifact),
        (both, artifact, creature),
        (artifact, creature, both),
    ] {
        let a = pick(&first, Opt::Object(a));
        let (_, second) = run(&mut { original }, &[a]);
        let b = pick(&second.unwrap(), Opt::Object(b));
        let mut state = original;
        let (_, third) = run(&mut state, &[a, b]);
        let third = third.unwrap();
        assert!(!offers(&third, Opt::Object(c)));
        let done = pick(&third, Opt::Done);
        let mut state = original;
        let (taken, next) = run(&mut state, &[a, b, done]);
        assert!(next.is_none());
        let taken = taken.unwrap();
        assert_eq!(taken.count(), 2);
        assert_eq!(state.zone(ZoneKey::Of(player, Zone::Hand)), taken);
        assert_eq!(state.library_cards_from_top(player).next(), Some(below));
    }
}

#[test]
fn declining_a_reveal_puts_all_revealed_cards_on_the_bottom_in_random_order() {
    use vellum_card::{LibraryOrder, LibraryRest, Taken};

    let deck: Vec<_> = REVEAL_DECK
        .iter()
        .copied()
        .chain([(1, "Test Unrevealed Land")])
        .collect();
    let table = GameTable::new(Format::CONSTRUCTED, &REVEAL_CARDS, [&deck, &deck]).unwrap();
    let mut scratch = Scratch::recording();
    let player = Seat::P0;
    let mut changed_order = false;
    for seed in 1..=6 {
        let mut state = State::new(&table, seed, Profile::EXACT).unwrap();
        let below = find(&state, &table, player, "Test Unrevealed Land");
        let source = state.object_ref(below);
        library::put_into(
            &mut Game::new(&mut state, &table, &mut scratch.events),
            player,
            source,
            Place::Bottom,
        )
        .unwrap();
        let order = |state: &State| {
            state
                .library_cards_from_top(player)
                .filter(|&slot| slot != below)
                .map(|slot| state.definition_name(&table, slot))
                .collect::<Vec<_>>()
        };
        let before = order(&state);
        let (taken, next) = resolving(
            &table,
            &mut state,
            &mut scratch,
            source,
            &[0], // Done is the first option before any picks.
            |game, resolution| {
                library::dig(
                    game,
                    resolution,
                    player,
                    10,
                    Taken::OneOfEachType,
                    0,
                    false,
                    LibraryRest::Bottom(LibraryOrder::Random),
                )
            },
        );
        assert!(next.is_none());
        assert!(taken.unwrap().is_empty());
        assert_eq!(state.library_cards_from_top(player).next(), Some(below));
        let after = order(&state);
        changed_order |= before != after;
    }
    assert!(changed_order, "the cards did not change order for any seed");
}

#[test]
fn a_revealed_permanent_is_optional_and_the_rest_go_to_the_graveyard() {
    use vellum_card::{Filter, LibraryRest, Taken};

    let deck = [
        (1, "Test Artifact Creature"),
        (1, "Test Other Creature"),
        (1, "Test Instant"),
        (1, "Test Land"),
    ];
    let table = GameTable::new(Format::CONSTRUCTED, &REVEAL_CARDS, [&deck, &deck]).unwrap();
    let original = State::new(&table, 1, Profile::EXACT).unwrap();
    let player = Seat::P0;
    let want = find(&original, &table, player, "Test Artifact Creature");
    let instant = find(&original, &table, player, "Test Instant");
    let source = original.object_ref(want);
    let looked = library::top(&original, player, 4);
    let run = |state: &mut State, answers: &[u8]| {
        resolving(
            &table,
            state,
            &mut Scratch::recording(),
            source,
            answers,
            |game, resolution| {
                library::dig(
                    game,
                    resolution,
                    player,
                    4,
                    Taken::MayTakeRevealed(Filter::Types(Types::PERMANENT)),
                    0,
                    false,
                    LibraryRest::Graveyard,
                )
            },
        )
    };
    let mut shown = original;
    let (_, whether) = run(&mut shown, &[]);
    let whether = whether.unwrap();
    assert!(looked.all(|slot| shown.knows(player.opponent(), slot)));
    assert!(!whether.about.contains(instant));
    let yes = pick(&whether, Opt::Yes);
    let no = pick(&whether, Opt::No);
    let (_, choose) = run(&mut { original }, &[yes]);
    let choose = choose.unwrap();
    assert!(!choose.object_candidates().any(|slot| slot == instant));
    let at = choose
        .object_candidates()
        .position(|slot| slot == want)
        .unwrap();

    for (answers, expected) in [
        (vec![no], Bitboard::EMPTY),
        (vec![yes, u8::try_from(at).unwrap()], Bitboard::single(want)),
    ] {
        let mut state = original;
        let (taken, next) = run(&mut state, &answers);
        assert!(next.is_none());
        assert_eq!(taken.unwrap(), expected);
        assert_eq!(state.zone(ZoneKey::Of(player, Zone::Hand)), expected);
        assert_eq!(
            state.zone(ZoneKey::Of(player, Zone::Graveyard)),
            looked & !expected
        );
    }
}
