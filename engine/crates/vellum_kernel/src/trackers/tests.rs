//! The Trackers store's tests: which games keep a tracker or a count, what ends one, what it
//! tells apart and what it keeps across layouts.

use vellum_card::effect::build::{gain_life, if_then, permanents, sequence, you};
use vellum_card::{Ability, Amount, CardDef, Condition, Effect, Face, Filter, Objects, Types};

use super::*;
use crate::event::Sink;
use crate::format::Format;
use crate::layout::{Large, Table};
use crate::object::Derived;
use crate::profile::Profile;
use crate::rule_changes::Rules;
use crate::rule_changes::fixtures::LOYALTY;
use crate::table::CardTable;
use crate::zone::Place;
use crate::{LargeSlot, Seat, Slot};

static BEAR: CardDef = CardDef {
    name: "Test Bear",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A planeswalker with a loyalty ability that untaps the permanents that attacked this turn,
/// and a static ability that reads whether it entered this turn.
static WALKER: CardDef = CardDef {
    name: "Test Walker",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::PLANESWALKER,
        loyalty: Some(3),
        abilities: &[
            Ability::rule_change(&LOYALTY).only_if(&Condition::EnteredThisTurn(Objects::This)),
            Ability::loyalty(1).effect(&Effect::Untap(permanents(Filter::AttackedThisTurn))),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "You gain life equal to the number of spells you cast this turn, then equal to the number
/// of cards you drew this turn. If you drew a card in your draw step this turn, you gain 1
/// life. If you attacked this turn, you gain 1 life. If you lost life this turn, you gain 1
/// life": every count read.
static TALLY: CardDef = CardDef {
    name: "Test Tally",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&sequence(&[
            Effect::GainLife {
                player: you(),
                amount: Amount::SpellsCast(you()),
            },
            Effect::GainLife {
                player: you(),
                amount: Amount::CardsDrawn(you()),
            },
            if_then(Condition::DrewInDrawStep(you()), &gain_life(you(), 1)),
            if_then(Condition::AttackedThisTurn(you()), &gain_life(you(), 1)),
            if_then(Condition::LostLifeThisTurn(you()), &gain_life(you(), 1)),
        ]))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&BEAR, &WALKER, &TALLY]);

/// A game of bears with `walkers` of the second player's cards a planeswalker, and two of
/// the first player's bears on the battlefield.
fn game(walkers: u8) -> (GameTable, State, [Slot; 2]) {
    let bears: &[(u8, &str)] = &[(40, "Test Bear")];
    let mixed = [(40 - walkers, "Test Bear"), (walkers, "Test Walker")];
    let t = GameTable::new(
        Format::CONSTRUCTED,
        &CARDS,
        [bears, if walkers == 0 { bears } else { &mixed }],
    )
    .unwrap();
    let mut s = State::new(&t, 7, Profile::EXACT).unwrap();
    let slots = [s.library(Seat::P0)[0], s.library(Seat::P0)[1]];
    for slot in slots {
        s.board().place(slot, Zone::Battlefield).unwrap();
    }
    (t, s, slots)
}

/// Stores layer results with no continuous effect, as the rules' recompute would.
fn derive<L: Layout>(t: &GameTable, s: &mut State<L>) {
    let Some(mut cache) = s.rederive() else {
        return;
    };
    for i in 0..cache.battlefield().len() {
        let what = cache.copiable(cache.battlefield()[i]);
        cache.results()[i] = Derived {
            power: L::Pt::from(what.power(t)),
            toughness: L::Pt::from(what.toughness(t)),
            types: what.face(t).types,
            ..Derived::default()
        };
    }
    cache.finish(
        (crate::event::Listens::NONE, crate::event::Replaces::NONE),
        Table::filled(Rules::NONE),
        crate::static_ability::Inputs::NONE,
        false,
        crate::derive::ManaChanges::default(),
        crate::bitboard::Bitboard::EMPTY,
    );
}

#[test]
fn a_tracker_is_kept_only_in_a_game_with_a_card_that_reads_it() {
    // No card of the game reads either tracker: the rules' write is one AND, and nothing
    // is kept.
    let (t, mut s, [a, _]) = game(0);
    for tracker in Tracker::ALL {
        assert!(!t.can(tracker.capability()));
        s.track(&t, tracker, s.permanent_at(a).unwrap());
        assert!(!s.tracked(tracker, a));
    }
    assert_eq!(s.trackers, Trackers::empty());
    assert_eq!(s.check_stores(&t), Ok(()));
    // One arranged all the same breaks the store's invariant.
    s.board().set_tracked(a, Tracker::EnteredThisTurn, true);
    assert!(s.check_stores(&t).is_err());

    // One card that reads them, in either deck, and both are kept for every permanent.
    let (t, mut s, [a, b]) = game(1);
    for tracker in Tracker::ALL {
        assert!(t.can(tracker.capability()));
        s.track(&t, tracker, s.permanent_at(a).unwrap());
        assert!(s.tracked(tracker, a) && !s.tracked(tracker, b));
        assert!(Observation::new(&s, Seat::P1).tracked(tracker, a));
    }
    assert_eq!(s.check_stores(&t), Ok(()));
    // A tracker keys no slot: a tracked permanent leaves by the move's common path.
    assert!(s.keyed.is_empty());
}

#[test]
fn a_tracker_ends_with_the_turn_and_as_its_permanent_leaves() {
    let (t, mut s, [a, b]) = game(1);
    for slot in [a, b] {
        s.track(&t, Tracker::EnteredThisTurn, s.permanent_at(slot).unwrap());
        s.track(&t, Tracker::LoyaltyActivated, s.permanent_at(slot).unwrap());
        s.track(&t, Tracker::AttackedThisTurn, s.permanent_at(slot).unwrap());
    }
    // A checkpoint of the board would lose what the turn has noted.
    assert_eq!(
        s.stores_lingering(&t),
        Some("Test Bear entered this turn".to_owned())
    );

    // The object the card becomes is new (CR 400.7), back on the battlefield included:
    // nothing is tracked of it until the rules note it again. The other's stay.
    s.move_object(&mut Sink::off(), a, Zone::Graveyard, Place::Top)
        .unwrap();
    assert_eq!(s.trackers(a), Tracked::default());
    assert_eq!(s.check_stores(&t), Ok(()));
    s.move_object(&mut Sink::off(), a, Zone::Battlefield, Place::Top)
        .unwrap();
    assert_eq!(s.trackers(a), Tracked::default());
    s.track(&t, Tracker::EnteredThisTurn, s.permanent_at(a).unwrap());
    assert!(s.trackers(a).has(Tracker::EnteredThisTurn));
    assert!(!s.trackers(a).has(Tracker::LoyaltyActivated));
    assert!(!s.trackers(a).has(Tracker::AttackedThisTurn));
    assert!(Tracker::ALL.into_iter().all(|k| s.trackers(b).has(k)));

    // The next turn begins with nothing noted of it.
    s.begin_turn().unwrap();
    assert_eq!(s.trackers, Trackers::empty());
    assert_eq!(s.stores_lingering(&t), None);
}

#[test]
fn phasing_preserves_a_permanents_turn_trackers() {
    let (t, mut s, [a, _]) = game(1);
    s.track(&t, Tracker::EnteredThisTurn, s.permanent_at(a).unwrap());
    s.track(&t, Tracker::LoyaltyActivated, s.permanent_at(a).unwrap());
    let tracked = s.trackers(a);
    let slots = Bitboard::single(a);
    derive(&t, &mut s);

    s.phase_out(&t, s.permanents_in(slots)).unwrap();
    derive(&t, &mut s);
    assert_eq!(s.trackers(a), tracked);
    assert_eq!(s.check_invariants(&t), Ok(()));

    s.phase_in(s.phasing_in_for(s.object(a).owner().unwrap()))
        .unwrap();
    derive(&t, &mut s);
    assert_eq!(s.trackers(a), tracked);
    assert_eq!(s.check_invariants(&t), Ok(()));
}

#[test]
fn signature_tells_two_permanents_apart_by_a_tracker() {
    let (t, mut s, [a, b]) = game(1);
    let same = |t: &GameTable, s: &mut State| {
        derive(t, s);
        s.signature(a) == s.signature(b)
    };
    assert!(same(&t, &mut s));
    // Nothing else about a permanent says a loyalty ability of it was activated.
    s.track(&t, Tracker::LoyaltyActivated, s.permanent_at(a).unwrap());
    assert_eq!(s.object(a).flags(), s.object(b).flags());
    assert!(!same(&t, &mut s));
    s.track(&t, Tracker::LoyaltyActivated, s.permanent_at(b).unwrap());
    assert!(same(&t, &mut s));
    s.track(&t, Tracker::EnteredThisTurn, s.permanent_at(b).unwrap());
    assert!(!same(&t, &mut s));
}

#[test]
fn trackers_survive_small_to_large_and_back() {
    let (t, mut small, [a, b]) = game(1);
    small.track(&t, Tracker::EnteredThisTurn, small.permanent_at(a).unwrap());
    small.track(
        &t,
        Tracker::LoyaltyActivated,
        small.permanent_at(b).unwrap(),
    );
    derive(&t, &mut small);

    let large: State<Large> = small.widen();
    let wide = |slot: Slot| slot.to::<LargeSlot>().unwrap();
    assert!(large.tracked(Tracker::EnteredThisTurn, wide(a)));
    assert!(!large.tracked(Tracker::LoyaltyActivated, wide(a)));
    assert!(large.tracked(Tracker::LoyaltyActivated, wide(b)));
    assert_eq!(large.check_stores(&t), Ok(()));
    assert_eq!(large.fits::<Small>(&t), Ok(()));
    let back: State<Small> = large.relayout();
    assert_eq!(back, small);
}

/// A game of bears, with a Test Tally in the second player's deck if `reads`.
fn counting(reads: bool) -> (GameTable, State) {
    let bears: &[(u8, &str)] = &[(40, "Test Bear")];
    let mixed: &[(u8, &str)] = &[(39, "Test Bear"), (1, "Test Tally")];
    let t = GameTable::new(
        Format::CONSTRUCTED,
        &CARDS,
        [bears, if reads { mixed } else { bears }],
    )
    .unwrap();
    let s = State::new(&t, 7, Profile::EXACT).unwrap();
    (t, s)
}

#[test]
fn a_count_is_kept_only_in_a_game_with_a_card_that_reads_it() {
    // No card of the game reads a count: the rules' write is one AND, and nothing is kept.
    let (t, mut s) = counting(false);
    let active = s.turn().active();
    for count in Count::ALL {
        assert!(!t.can(count.capability()));
        s.count(&t, count, active).unwrap();
        assert_eq!(s.counted(count, active), 0);
    }
    assert_eq!(s.trackers, Trackers::empty());
    assert_eq!(s.check_stores(&t), Ok(()));
    // One arranged all the same breaks the store's invariant.
    s.board().set_counted(active, Count::SpellsCast, 1);
    assert!(s.check_stores(&t).is_err());

    // A card that reads them, in either deck, and each is kept for each player.
    let (t, mut s) = counting(true);
    let other = s.next_player(active);
    for count in Count::ALL {
        assert!(t.can(count.capability()));
        s.count(&t, count, active).unwrap();
        s.count(&t, count, active).unwrap();
        assert_eq!(s.counted(count, active), 2);
        assert_eq!(s.counted(count, other), 0);
        assert_eq!(Observation::new(&s, other).counted(count, active), 2);
    }
    s.count(&t, Count::SpellsCast, other).unwrap();
    assert_eq!(s.counted(Count::SpellsCast, other), 1);
    assert_eq!(s.check_stores(&t), Ok(()));
    // A player draws in their own draw step only, on their own turn (CR 504.1).
    s.board().set_counted(other, Count::DrewInDrawStep, 1);
    assert!(s.check_stores(&t).is_err());
}

#[test]
fn a_count_ends_with_the_turn_and_survives_small_to_large_and_back() {
    let (t, mut s) = counting(true);
    let active = s.turn().active();
    s.count(&t, Count::CardsDrawn, active).unwrap();
    s.count(&t, Count::SpellsCast, s.next_player(active))
        .unwrap();
    // A checkpoint of the board would lose what the turn has counted.
    assert!(s.stores_lingering(&t).is_some());

    let large: State<Large> = s.widen();
    for count in Count::ALL {
        for player in s.players().in_seat_order() {
            assert_eq!(
                large.counted(count, player),
                u64::from(s.counted(count, player))
            );
        }
    }
    assert_eq!(large.check_stores(&t), Ok(()));
    let back: State<Small> = large.relayout();
    assert_eq!(back, s);

    // The next turn begins with nothing counted.
    s.begin_turn().unwrap();
    assert_eq!(s.trackers, Trackers::empty());
    assert_eq!(s.stores_lingering(&t), None);
}

/// A count no card of the game reads stays zero, and a zero count after the first three adds
/// nothing to the store's hash: an empty store hashes as its first two sets alone, as it did
/// before the later counts were added, so a saved game's hashes still hold.
#[test]
fn a_later_count_at_zero_leaves_the_hash_as_it_was() {
    use std::hash::{DefaultHasher, Hasher as _};
    fn hash(value: &impl std::hash::Hash) -> u64 {
        let mut h = DefaultHasher::new();
        value.hash(&mut h);
        h.finish()
    }
    let (t, mut s) = counting(true);
    let active = s.turn().active();
    assert_eq!(hash(&s.trackers), hash(&&s.trackers.sets[..2]));
    s.count_by(&t, Count::LifeLost, active, 3).unwrap();
    assert_eq!(s.counted(Count::LifeLost, active), 3);
    assert_ne!(hash(&s.trackers), hash(&&s.trackers.sets[..2]));
}

#[test]
fn the_turn_clears_turn_flags_and_colors_cast_but_keeps_game_spells_cast() {
    let mut trackers = Trackers::<Small>::empty();
    trackers.turn_flags[0] = TurnFlag::LeftBattlefield.bit() | TurnFlag::LifeGained.bit();
    trackers.game_spells_cast[1] = 1;
    trackers.colors_cast[0] = vellum_card::Colors::BLUE;
    trackers.begin_turn();
    assert_eq!(trackers.turn_flags, [0, 0]);
    assert_eq!(trackers.colors_cast, [vellum_card::Colors::NONE; 2]);
    assert_eq!(trackers.game_spells_cast, [0, 1]);
    let large: Trackers<Large> = trackers.relayout();
    assert_eq!(large.game_spells_cast[..2], [0, 1]);
}
