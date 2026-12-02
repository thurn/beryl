//! The rollout policy's answer to a card name of a kind (`Purpose::CardNameOfKind`), as Cabal
//! Therapy's "Choose a nonland card name": the name of a card it has seen in the other player's
//! hand, else the first name offered.

use beryl_engine::card::{
    Ability, CardDef, CardShape, ChosenKind, Effect, Face, Objects, Players, Purpose, SpecIx,
    TargetSpec, Types,
};
use beryl_engine::chosen::ChosenValue;
use beryl_engine::event::Sink;
use beryl_engine::filter::Filter;
use beryl_engine::two_player::TwoPlayerSeat as _;
use beryl_engine::zone::Place;
use beryl_engine::{
    CardTable, Choice, Decision, DecisionKind, Format, GameTable, Observation, Opt, Profile,
    Replay, Scratch, Seat, Slot, Small, State, Step, Zone, ZoneKey, apply, next, observe,
};
use beryl_search::RolloutPolicy;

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

static LAND: CardDef = CardDef {
    name: "Test Land",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY.types(Types::LAND)],
};

/// Nonland cards that only sit in hands and libraries.
static SPELLS: [CardDef; 3] = [
    spell("Test Spell A"),
    spell("Test Spell B"),
    spell("Test Spell C"),
];

const fn spell(name: &'static str) -> CardDef {
    const SORCERY: &[Face] = &[Face::EMPTY.types(Types::SORCERY)];
    CardDef {
        name,
        shape: CardShape::Single,
        tokens: &[],
        faces: SORCERY,
    }
}

static CARDS: CardTable = CardTable::new(&[&LAND, &THERAPY, &SPELLS[0], &SPELLS[1], &SPELLS[2]]);

/// The name of the card in `slot`, as the catalog numbers it, read by its owner.
fn number(s: &State, owner: Seat, slot: Slot) -> u8 {
    ChosenValue::<Small>::Name(Observation::new(s, owner).card(slot)).number()
}

/// A game in which the starting player's opponent holds one of each spell, the player knows
/// those in `revealed`, and the player has cast Therapy on them: the policy's answer to its
/// name, and the hand.
fn policy_names(revealed: &[usize]) -> (u8, Decision, [Slot; 3], State) {
    let deck = &[
        (10, LAND.name),
        (2, THERAPY.name),
        (2, SPELLS[0].name),
        (2, SPELLS[1].name),
        (2, SPELLS[2].name),
    ][..];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let policy = RolloutPolicy::new(&t);
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    let mut x = Scratch::new();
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
    let them = me.opponent();
    // Hands of exactly what the test needs.
    let take = |s: &mut State, seat: Seat, name: &str| -> Slot {
        let library = s.zone(ZoneKey::Of(seat, Zone::Library));
        let slot = Slot::all()
            .find(|&slot| library.contains(slot) && s.definition_name(&t, slot) == name)
            .unwrap();
        s.move_object(&mut Sink::off(), slot, Zone::Hand, Place::Top)
            .unwrap();
        slot
    };
    for seat in [me, them] {
        let hand = s.zone(ZoneKey::Of(seat, Zone::Hand));
        for slot in Slot::all().filter(|&slot| hand.contains(slot)) {
            s.move_object(&mut Sink::off(), slot, Zone::Library, Place::Bottom)
                .unwrap();
        }
    }
    let therapy = take(&mut s, me, THERAPY.name);
    let hand = [0, 1, 2].map(|i| take(&mut s, them, SPELLS[i].name));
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

#[test]
fn a_rollout_names_a_card_it_has_seen_in_the_hand() {
    let (named, d, hand, s) = policy_names(&[1]);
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
    let (named, d, _, _) = policy_names(&[]);
    assert_eq!(d.candidates.option(Choice(0)), Some(Opt::Number(named)));
}
