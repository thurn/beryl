//! The rollout policy's answer to a card name of a kind (`Purpose::CardNameOfKind`), as Cabal
//! Therapy's "Choose a nonland card name": the name of a card it has seen in the other player's
//! hand, else the first name offered.

use std::sync::LazyLock;
use vellum_engine::card::{
    Ability, CardDef, CardShape, ChosenKind, Effect, Face, Objects, Players, Purpose, SpecIx,
    TargetSpec, Types,
};
use vellum_engine::chosen::{ANOTHER, ChosenValue};
use vellum_engine::event::Sink;
use vellum_engine::filter::Filter;
use vellum_engine::two_player::TwoPlayerSeat as _;
use vellum_engine::zone::Place;
use vellum_engine::{
    CardTable, Choice, Decision, DecisionKind, Decklist, Format, GameTable, Observation, Opt,
    Profile, Replay, Scratch, Seat, Slot, Small, State, Step, Zone, ZoneKey, apply, next, observe,
};
use vellum_search::RolloutPolicy;

const NONLAND: Filter = Filter::Not(&Filter::Types(Types::LAND));
const THEM: Players = Players::Target(SpecIx::new(0));

/// The cards in the target player's hand that pass `filter`.
const fn their_hand(filter: Filter) -> Objects {
    Objects::InZoneOf {
        zone: Zone::Hand,
        players: &THEM,
        filter,
    }
}

/// Cabal Therapy's text, as a sorcery with no cost.
static THERAPY: CardDef = CardDef {
    name: "Test Therapy",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(vellum_engine::card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::opponent())
            .effect(&Effect::Sequence(&[
                Effect::ChooseValue {
                    player: Players::You,
                    kind: ChosenKind::CardName,
                    among: Some(&NONLAND),
                },
                Effect::Reveal(their_hand(Filter::Any)),
                Effect::DiscardCards(their_hand(Filter::HasChosenName)),
            ]))])],
};

/// A card whose catalog includes every name, even the ones Therapy excludes.
static ANY_NAMER: CardDef = CardDef {
    name: "Test Any Namer",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(vellum_engine::card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&Effect::ChooseValue {
            player: Players::You,
            kind: ChosenKind::CardName,
            among: Some(&Filter::Any),
        })])],
};

static LAND: CardDef = CardDef {
    name: "Test Land",
    shape: CardShape::Single,
    tokens: &[],
    faces: LAND_FACE,
};

/// A land whose name a game's catalog puts after every other name, where only the second
/// deck holds it.
static LATE_LAND: CardDef = CardDef {
    name: "Test Late Land",
    shape: CardShape::Single,
    tokens: &[],
    faces: LAND_FACE,
};

const LAND_FACE: &[Face] = &[Face::EMPTY.types(Types::LAND)];

/// Nonland cards that only sit in hands and libraries.
static SPELLS: [CardDef; 3] = [
    spell("Test Spell A"),
    spell("Test Spell B"),
    spell("Test Spell C"),
];

const fn spell(name: &'static str) -> CardDef {
    const SORCERY: &[Face] = &[Face::EMPTY
        .cost(vellum_engine::card::ManaCost::NONE)
        .types(Types::SORCERY)];
    CardDef {
        name,
        shape: CardShape::Single,
        tokens: &[],
        faces: SORCERY,
    }
}

/// How many nonland names a catalog of one page holds before its "another card".
const PAGE: usize = 62;

/// Enough more nonland names to fill a page with Therapy's and the three spells'.
const FILLERS: usize = PAGE - 3;

/// The name of the `i`th filler spell.
fn filler(i: usize) -> &'static str {
    static NAMES: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
        (0..FILLERS)
            .map(|i| &*Box::leak(format!("Test Filler {i}").into_boxed_str()))
            .collect()
    });
    NAMES[i]
}

/// Every card of these tests.
static CARDS: LazyLock<CardTable> = LazyLock::new(|| {
    let fillers = (0..FILLERS).map(|i| &*Box::leak(Box::new(spell(filler(i)))));
    let fixed: [&'static CardDef; 7] = [
        &LAND, &LATE_LAND, &THERAPY, &SPELLS[0], &SPELLS[1], &SPELLS[2], &ANY_NAMER,
    ];
    CardTable::new(Box::leak(fixed.into_iter().chain(fillers).collect()))
});

/// The deck of the first tests, for both players.
const SMALL_DECK: &Decklist = &[
    (10, LAND.name),
    (2, THERAPY.name),
    (2, SPELLS[0].name),
    (2, SPELLS[1].name),
    (2, SPELLS[2].name),
];

/// Two decks with Therapy's name, the three spells' and `nonland - 4` fillers' (the first
/// deck the first half of them, the second the rest) and the late land in the second, which
/// the catalog puts after every nonland name.
fn long_decks(nonland: usize) -> [Vec<(u8, &'static str)>; 2] {
    let spells = || {
        [THERAPY.name, SPELLS[0].name, SPELLS[1].name, SPELLS[2].name]
            .map(|name| (2, name))
            .into_iter()
    };
    let fillers = nonland - 4;
    let half = fillers / 2;
    let first = spells()
        .chain((0..half).map(|i| (1, filler(i))))
        .chain([(10, LAND.name)]);
    let second = spells()
        .chain((half..fillers).map(|i| (1, filler(i))))
        .chain([(4, LATE_LAND.name)]);
    [first.collect(), second.collect()]
}

/// The name of the card in `slot`, as the catalog numbers it, read by its owner.
fn number(s: &State, owner: Seat, slot: Slot) -> u8 {
    ChosenValue::<Small>::Name(Observation::new(s, owner).card(slot)).number()
}

/// The first Therapy name decision of a game of `decks` in which the starting player's
/// opponent holds just the cards `hand` names, the player knows those at the indices
/// `revealed`, and the player has cast Therapy on them: the policy's answer to it, the
/// decision, the hand's slots and the game. The first seed from 3 whose opponent's library
/// holds the hand is played, as a card only the second deck holds is in only one player's.
fn policy_names(
    decks: [&Decklist; 2],
    hand: &[&str],
    revealed: &[usize],
) -> (u8, Decision, Vec<Slot>, State) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, decks).unwrap();
    let policy = RolloutPolicy::new(&t);
    let mut x = Scratch::new();
    let in_library = |s: &State, seat: Seat, name: &str| {
        let library = s.zone(ZoneKey::Of(seat, Zone::Library));
        Slot::all().find(|&slot| library.contains(slot) && s.definition_name(&t, slot) == name)
    };
    let (mut s, me) = (3..64)
        .find_map(|seed| {
            let mut s = State::new(&t, seed, Profile::EXACT).unwrap();
            // Both players keep, up to the first priority.
            let me: Seat = loop {
                let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
                    panic!("the game ended before it began");
                };
                if d.kind == DecisionKind::Priority {
                    break d.player;
                }
                let keep = (0..d.len())
                    .map(|i| Choice(i as u16))
                    .find(|&c| d.candidates.option(c) == Some(Opt::Keep))
                    .unwrap_or(Choice(0));
                apply(&mut s, &t, &mut x, &mut Replay, keep);
            };
            // Hands go back to the libraries, so that the libraries hold every card.
            for seat in [me, me.opponent()] {
                let hand = s.zone(ZoneKey::Of(seat, Zone::Hand));
                for slot in Slot::all().filter(|&slot| hand.contains(slot)) {
                    s.move_object(&mut Sink::off(), slot, Zone::Library, Place::Bottom)
                        .unwrap();
                }
            }
            let held = hand
                .iter()
                .all(|name| in_library(&s, me.opponent(), name).is_some());
            held.then_some((s, me))
        })
        .expect("a seed whose opponent's library holds the hand");
    let them = me.opponent();
    // Hands of exactly what the test needs.
    let mut take = |seat: Seat, name: &str| -> Slot {
        let slot = in_library(&s, seat, name).unwrap();
        s.move_object(&mut Sink::off(), slot, Zone::Hand, Place::Top)
            .unwrap();
        slot
    };
    let therapy = take(me, THERAPY.name);
    let hand: Vec<Slot> = hand.iter().map(|name| take(them, name)).collect();
    for &i in revealed {
        s.reveal(&mut Sink::off(), them, hand[i]);
    }
    for _ in 0..20 {
        let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
            panic!("the game ended");
        };
        if d.prompt.purpose == Purpose::CardNameOfKind {
            assert_eq!(d.player, me);
            let choice = policy.choose(&t, observe(&s, &t, &mut x, d.decider), &d);
            let Some(Opt::Number(n)) = d.candidates.option(choice) else {
                panic!("a name is a number");
            };
            return (n, d, hand, s);
        }
        let cast = (0..d.len()).map(|i| Choice(i as u16)).find(
            |&c| matches!(d.candidates.option(c), Some(Opt::Cast { slot, .. }) if slot == therapy),
        );
        apply(&mut s, &t, &mut x, &mut Replay, cast.unwrap_or(Choice(0)));
    }
    panic!("Therapy never asked for a name");
}

/// The three spells, one each, as the hand of the first tests.
const SPELL_HAND: [&str; 3] = [SPELLS[0].name, SPELLS[1].name, SPELLS[2].name];

#[test]
fn a_rollout_names_a_card_it_has_seen_in_the_hand() {
    let (named, d, hand, s) = policy_names([SMALL_DECK; 2], &SPELL_HAND, &[1]);
    let them = d.player.opponent();
    assert_eq!(named, number(&s, them, hand[1]), "the card it saw");
    assert_ne!(
        d.candidates.option(Choice(0)),
        Some(Opt::Number(named)),
        "not the first"
    );
}

#[test]
fn a_rollout_that_has_seen_nothing_names_the_first_name() {
    let (named, d, _, _) = policy_names([SMALL_DECK; 2], &SPELL_HAND, &[]);
    assert_eq!(d.candidates.option(Choice(0)), Some(Opt::Number(named)));
}

/// The last option of `d`, and whether it is "another card".
fn ends_in_another(d: &Decision) -> bool {
    d.candidates.option(Choice(d.len() as u16 - 1)) == Some(Opt::Number(ANOTHER))
}

/// Sixty-two nonland names and "another card" fill one decision, and that page is the last:
/// its "another card" names a card not in the game. A known land, whose name comes after
/// every nonland name but which "a nonland card name" excludes, is no reason to name it.
#[test]
fn a_rollout_names_no_other_card_on_a_full_last_page() {
    let [first, second] = long_decks(PAGE);
    let hand = [SPELLS[0].name, LATE_LAND.name];
    let (named, d, _, _) = policy_names([&first, &second], &hand, &[1]);
    assert_eq!(d.len(), PAGE + 1, "one full page");
    assert!(ends_in_another(&d));
    assert_eq!(d.candidates.option(Choice(0)), Some(Opt::Number(named)));
}

/// With sixty-three nonland names the first page offers sixty-two and "another card", which
/// opens the next. A known land is not on the next page, so the policy names the first name.
#[test]
fn a_rollout_does_not_page_for_a_land_it_has_seen() {
    let [first, second] = long_decks(PAGE + 1);
    let (named, d, _, _) = policy_names([&first, &second], &[LATE_LAND.name], &[0]);
    assert_eq!(d.len(), PAGE + 1, "a full first page");
    assert!(ends_in_another(&d));
    assert_eq!(d.candidates.option(Choice(0)), Some(Opt::Number(named)));
}

/// A known nonland card whose name is on the next page opens it.
#[test]
fn a_rollout_pages_for_a_card_it_has_seen_on_a_later_page() {
    let [first, second] = long_decks(PAGE + 1);
    let last = filler(PAGE + 1 - 4 - 1);
    let (named, d, _, _) = policy_names([&first, &second], &[last], &[0]);
    assert!(ends_in_another(&d));
    assert_eq!(named, ANOTHER);
}

/// Another card accepts both every offered name and the revealed land. Only the naming
/// effect that asked this question determines whether the land appears on a later page.
#[test]
fn a_rollout_does_not_page_for_another_cards_filter() {
    for names_before_any_namer in [PAGE - 1, PAGE] {
        let [first, mut second] = long_decks(names_before_any_namer);
        second.insert(0, (1, ANY_NAMER.name));
        let (named, d, _, _) = policy_names([&first, &second], &[LATE_LAND.name], &[0]);
        assert_eq!(d.len(), PAGE + 1);
        assert!(ends_in_another(&d));
        assert_eq!(d.candidates.option(Choice(0)), Some(Opt::Number(named)));
    }
}
