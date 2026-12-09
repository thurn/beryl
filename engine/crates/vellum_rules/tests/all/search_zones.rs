//! A search of another player's graveyard, hand and library for cards with the same name as a
//! target (`Effect::SearchZones`, `Filter::SameNameAs`), and a search that exiles what it finds
//! (`Found::Exile`), through test cards shaped like Surgical Extraction ("Search its owner's
//! graveyard, hand, and library for any number of cards with the same name as that card and
//! exile them. Then that player shuffles."), Ugin, Eye of the Storms ("Search your library for
//! any number of colorless nonland cards, exile them, then shuffle.") and Maelstrom Pulse
//! ("all other permanents with the same name as that permanent").

use vellum_card::definition::Shape;
use vellum_card::effect::build::{destroy, search_zones};
use vellum_card::{
    Ability, Amount, CardDef, Cost, Effect, Face, FaceIx, Filter, Found, ObjectAbility, Objects,
    Players, Purpose, SpecIx, TargetSpec, Types,
};

use super::LAND;
use super::cast::Game;
use crate::facade::ids::{Seat, Slot};
use crate::facade::replacement::event::Event;
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile, Scratch};

/// The first target.
const THAT_CARD: Objects = Objects::Target(SpecIx::new(0));

static EXTRACTOR: CardDef = CardDef {
    name: "Test Extractor",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            // Surgical Extraction's search, on any card in a graveyard.
            Ability::activated(Cost::NONE)
                .targeting(&[TargetSpec::graveyard_card(Filter::Any)])
                .effect(&search_zones(
                    Players::You,
                    &Players::OwnerOf(THAT_CARD),
                    &[Zone::Graveyard, Zone::Hand, Zone::Library],
                    Filter::SameNameAs(&THAT_CARD),
                    Found::Exile,
                )),
            // Ugin's search, for creature cards in place of colorless nonland ones.
            Ability::activated(Cost::NONE).effect(&Effect::Search {
                player: Players::You,
                filter: Filter::Types(Types::CREATURE),
                count: Amount::Fixed(u8::MAX),
                found: Found::Exile,
            }),
            // Maelstrom Pulse's second half, on every permanent with the target's name.
            Ability::activated(Cost::NONE)
                .targeting(&[TargetSpec::permanent(Filter::Any)])
                .effect(&destroy(Objects::All {
                    zone: Zone::Battlefield,
                    filter: Filter::SameNameAs(&THAT_CARD),
                })),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A vanilla 2/2's face, which each test creature has under its own name.
const BODY: &[Face] = &[Face {
    types: Types::CREATURE,
    power: Some(2),
    toughness: Some(2),
    has_mana_cost: true,
    ..Face::EMPTY
}];

const fn creature(name: &'static str) -> CardDef {
    CardDef {
        name,
        shape: Shape::Single,
        faces: BODY,
        tokens: &[],
    }
}

static BEAR: CardDef = creature("Test Bear");
static WOLF: CardDef = creature("Test Wolf");
/// A card with one of the split card's two names.
static ICE: CardDef = creature("Test Ice");

const SPLIT: Shape = Shape::Split { fuse: false };
const HALF: Face = Face {
    types: Types::INSTANT,
    has_mana_cost: true,
    ..Face::EMPTY
};
static FIRE_ICE: CardDef = CardDef {
    name: "Test Fire // Test Ice",
    shape: SPLIT,
    faces: &[
        Face {
            name: "Test Fire",
            ..HALF
        }
        .for_shape(SPLIT, FaceIx::FRONT),
        Face {
            name: "Test Ice",
            ..HALF
        }
        .for_shape(SPLIT, FaceIx::BACK),
    ],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &EXTRACTOR, &BEAR, &WOLF, &ICE, &FIRE_ICE]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (1, "Test Extractor"),
    (4, "Test Bear"),
    (2, "Test Wolf"),
    (1, "Test Ice"),
    (2, "Test Fire // Test Ice"),
];

/// A game of [`DECK`] mirrors with the extractor on the starting player's battlefield.
fn game() -> (Game, Slot) {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let device = game.give(game.me, EXTRACTOR.name, Zone::Battlefield);
    (game, device)
}

/// Activates the extractor's `index`th ability, choosing `target` if it has one, and lets it
/// resolve up to its first question.
fn activate(game: &mut Game, device: Slot, index: u8, target: Option<Slot>) {
    game.pick(Opt::Activate {
        slot: device,
        ability: ObjectAbility::own(index),
    });
    // With one legal target, the target is chosen unasked.
    if let Some(target) = target
        && game.current().kind != DecisionKind::Priority
    {
        game.pick_object(target);
    }
    game.pass_both();
}

/// The cards of `player`'s named `name` in `zone`.
fn named(game: &Game, player: Seat, zone: Zone, name: &str) -> Vec<Slot> {
    let s = &game.s;
    super::fixture_slots(s.zone(ZoneKey::Of(player, zone)))
        .filter(|&slot| s.definition_name(&game.t, slot) == name)
        .collect()
}

/// The opponent's Bears: one in their graveyard (the target), one in their hand, and the two
/// left in their library. A Wolf in their hand is no candidate.
struct Bears {
    target: Slot,
    in_hand: Slot,
    in_library: Vec<Slot>,
}

fn opponents_bears(game: &mut Game) -> Bears {
    let them = game.them;
    let target = game.give(them, BEAR.name, Zone::Graveyard);
    let in_hand = game.give(them, BEAR.name, Zone::Hand);
    game.give(them, WOLF.name, Zone::Hand);
    let in_library = named(game, them, Zone::Library, BEAR.name);
    assert_eq!(in_library.len(), 2);
    Bears {
        target,
        in_hand,
        in_library,
    }
}

/// The open decision, which must be the searcher's pick, and its candidates.
fn search_candidates(game: &mut Game, searcher: Seat) -> Vec<Slot> {
    let d = game.current();
    assert_eq!(
        (d.kind, d.prompt.purpose, d.player),
        (DecisionKind::ChooseUpTo, Purpose::Search, searcher),
        "{d:?}"
    );
    (0..d.len())
        .filter_map(
            |i| match d.candidates.option(crate::facade::Choice(i as u16)) {
                Some(Opt::Object(slot)) => Some(slot),
                _ => None,
            },
        )
        .collect()
}

/// Takes every card the open search offers, one pick at a time, and returns how many.
fn take_all(game: &mut Game, searcher: Seat) -> usize {
    let mut taken = 0;
    loop {
        let d = game.current();
        if d.kind != DecisionKind::ChooseUpTo {
            return taken;
        }
        let Some(&first) = search_candidates(game, searcher).first() else {
            game.pick(Opt::Done);
            return taken;
        };
        game.pick(Opt::Object(first));
        taken += 1;
    }
}

fn shuffled(game: &mut Game, player: Seat) -> bool {
    game.x
        .events
        .drain()
        .any(|event| event == Event::LibraryShuffled { player })
}

#[test]
fn every_card_with_the_targets_name_in_its_owners_three_zones_is_exiled() {
    let (mut game, device) = game();
    let (me, them) = (game.me, game.them);
    let bears = opponents_bears(&mut game);
    game.x = Scratch::recording();
    activate(&mut game, device, 0, Some(bears.target));

    // The two Bears in the library are alike to the searcher, so one stands for both.
    let offered = search_candidates(&mut game, me);
    assert_eq!(offered.len(), 3, "{offered:?}");
    assert!(offered.contains(&bears.target) && offered.contains(&bears.in_hand));
    assert!(
        offered
            .iter()
            .all(|&slot| game.s.definition_name(&game.t, slot) == BEAR.name)
    );
    assert!(bears.in_library.iter().any(|slot| offered.contains(slot)));
    assert_eq!(take_all(&mut game, me), 4);

    assert_eq!(game.current().kind, DecisionKind::Priority);
    assert_eq!(named(&game, them, Zone::Exile, BEAR.name).len(), 4);
    assert!(named(&game, them, Zone::Graveyard, BEAR.name).is_empty());
    assert!(named(&game, them, Zone::Hand, BEAR.name).is_empty());
    assert!(named(&game, them, Zone::Library, BEAR.name).is_empty());
    assert_eq!(named(&game, them, Zone::Hand, WOLF.name).len(), 1);
    assert!(
        shuffled(&mut game, them),
        "the owner shuffles their library"
    );
    assert!(!shuffled(&mut game, me));
}

#[test]
fn the_searcher_may_take_some_of_the_cards_and_leave_the_target() {
    let (mut game, device) = game();
    let (me, them) = (game.me, game.them);
    let bears = opponents_bears(&mut game);
    activate(&mut game, device, 0, Some(bears.target));

    search_candidates(&mut game, me);
    game.pick(Opt::Object(bears.in_hand));
    game.pick(Opt::Object(bears.in_library[0]));
    game.pick(Opt::Done);

    assert_eq!(game.current().kind, DecisionKind::Priority);
    assert_eq!(named(&game, them, Zone::Exile, BEAR.name).len(), 2);
    assert_eq!(game.s.graveyard(them), &[bears.target]);
    assert!(named(&game, them, Zone::Hand, BEAR.name).is_empty());
    assert_eq!(named(&game, them, Zone::Library, BEAR.name).len(), 1);
}

#[test]
fn a_searcher_who_finds_nothing_exiles_nothing_and_the_owner_still_shuffles() {
    let (mut game, device) = game();
    let (me, them) = (game.me, game.them);
    let bears = opponents_bears(&mut game);
    game.x = Scratch::recording();
    activate(&mut game, device, 0, Some(bears.target));

    search_candidates(&mut game, me);
    game.pick(Opt::Done);

    assert_eq!(game.current().kind, DecisionKind::Priority);
    assert!(game.s.zone(ZoneKey::Of(them, Zone::Exile)).is_empty());
    assert_eq!(game.s.graveyard(them), &[bears.target]);
    assert_eq!(named(&game, them, Zone::Hand, BEAR.name), [bears.in_hand]);
    assert!(shuffled(&mut game, them));
}

#[test]
fn the_searcher_sees_the_owners_hand_and_library_and_the_owner_sees_nothing_new() {
    let (mut game, device) = game();
    let (me, them) = (game.me, game.them);
    let bears = opponents_bears(&mut game);
    let hand = game.s.zone(ZoneKey::Of(them, Zone::Hand));
    let library = game.s.zone(ZoneKey::Of(them, Zone::Library));
    let mine = game.s.zone(ZoneKey::Of(me, Zone::Library));
    assert!(
        library.all(|slot| !game.s.knows(me, slot)),
        "the searcher has not seen the library before"
    );
    let known_to_owner = |game: &Game| {
        super::fixture_slots(hand | library | mine)
            .filter(|&slot| game.s.knows(them, slot))
            .collect::<Vec<_>>()
    };
    let before = known_to_owner(&game);
    activate(&mut game, device, 0, Some(bears.target));

    search_candidates(&mut game, me);
    assert!((hand | library).all(|slot| game.s.knows(me, slot)));
    assert_eq!(known_to_owner(&game), before);
}

#[test]
fn a_search_of_your_own_library_exiles_any_number_of_cards_it_finds() {
    let (mut game, device) = game();
    let me = game.me;
    game.x = Scratch::recording();
    activate(&mut game, device, 1, None);

    let offered = search_candidates(&mut game, me);
    assert!(
        offered
            .iter()
            .all(|&slot| game.s.definition_name(&game.t, slot) != LAND.name),
        "only creature cards"
    );
    // Four Bears, two Wolves and the Ice.
    assert_eq!(take_all(&mut game, me), 7);
    assert_eq!(game.current().kind, DecisionKind::Priority);
    assert_eq!(named(&game, me, Zone::Exile, BEAR.name).len(), 4);
    assert_eq!(named(&game, me, Zone::Exile, WOLF.name).len(), 2);
    assert!(named(&game, me, Zone::Library, BEAR.name).is_empty());
    assert!(shuffled(&mut game, me));
}

#[test]
fn a_split_card_shares_a_name_with_a_card_named_as_either_half() {
    // Targeting the card named as the split card's second half finds both split cards.
    let (mut game, device) = game();
    let (me, them) = (game.me, game.them);
    let ice = game.give(them, ICE.name, Zone::Graveyard);
    let split = game.give(them, FIRE_ICE.name, Zone::Hand);
    let other_split = named(&game, them, Zone::Library, FIRE_ICE.name);
    activate(&mut game, device, 0, Some(ice));
    let mut offered = search_candidates(&mut game, me);
    offered.sort_unstable();
    let mut expected = vec![ice, split, other_split[0]];
    expected.sort_unstable();
    assert_eq!(offered, expected);

    // Targeting the split card finds the card named as its second half and the other split
    // card, which shares both names.
    let (mut game, device) = self::game();
    let (me, them) = (game.me, game.them);
    let split = game.give(them, FIRE_ICE.name, Zone::Graveyard);
    let ice = game.give(them, ICE.name, Zone::Hand);
    let other_split = named(&game, them, Zone::Library, FIRE_ICE.name);
    activate(&mut game, device, 0, Some(split));
    let mut offered = search_candidates(&mut game, me);
    offered.sort_unstable();
    let mut expected = vec![split, ice, other_split[0]];
    expected.sort_unstable();
    assert_eq!(offered, expected);
}

#[test]
fn a_permanent_copying_another_has_the_name_it_copied() {
    // A Wolf that became a copy of a Bear is named Test Bear, so a Bear targeted shares its
    // name and a Wolf targeted does not (CR 707.2: the name is a copiable value).
    let (mut game, device) = game();
    let them = game.them;
    let bear = game.give(them, BEAR.name, Zone::Battlefield);
    let copier = game.give(them, WOLF.name, Zone::Battlefield);
    let other_wolf = game.give(them, WOLF.name, Zone::Battlefield);
    let values = game.s.copiable(bear);
    let wolf_card = game.s.copiable(copier).record(&game.t).0;
    let permanent = game.s.permanent_at(copier).unwrap();
    game.s
        .become_copy(&game.t, wolf_card, permanent, values)
        .unwrap();
    game.current();
    activate(&mut game, device, 2, Some(other_wolf));

    let graveyard = game.s.graveyard(them);
    assert!(!graveyard.contains(&bear) && !graveyard.contains(&copier));
    assert!(graveyard.contains(&other_wolf));

    let (mut game, device) = self::game();
    let them = game.them;
    let bear = game.give(them, BEAR.name, Zone::Battlefield);
    let copier = game.give(them, WOLF.name, Zone::Battlefield);
    let values = game.s.copiable(bear);
    let wolf_card = game.s.copiable(copier).record(&game.t).0;
    let permanent = game.s.permanent_at(copier).unwrap();
    game.s
        .become_copy(&game.t, wolf_card, permanent, values)
        .unwrap();
    game.current();
    activate(&mut game, device, 2, Some(bear));

    let graveyard = game.s.graveyard(them);
    assert!(graveyard.contains(&bear) && graveyard.contains(&copier));
}

#[test]
fn a_text_change_on_the_searching_card_changes_no_name() {
    // A text-changing effect changes words such as land types and colors, never a name, so the
    // extractor whose text a change touched still finds the target's name and only it.
    use vellum_card::{Subtype, TextWord};

    use crate::facade::state::{Continuous, Duration};
    let (mut game, device) = game();
    let me = game.me;
    let bears = opponents_bears(&mut game);
    let change = TextWord::LandType(Subtype::Plains)
        .to(TextWord::LandType(Subtype::Island))
        .unwrap();
    let card = game.s.definition(device).record(&game.t).0;
    let effect = Continuous::Text(game.s.object_ref(device), change);
    game.s
        .start_effect(card, effect, Duration::Indefinite)
        .unwrap();
    activate(&mut game, device, 0, Some(bears.target));

    let offered = search_candidates(&mut game, me);
    assert!(offered.contains(&bears.target) && offered.contains(&bears.in_hand));
    assert!(
        offered
            .iter()
            .all(|&slot| game.s.definition_name(&game.t, slot) == BEAR.name)
    );
}
