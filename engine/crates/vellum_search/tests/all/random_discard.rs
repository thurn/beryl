//! Random discard uses the opponent's hand in each determinization.

use std::{collections::BTreeSet, sync::LazyLock};

use vellum_cards::{CARDS, names};
use vellum_engine::card::{
    Ability, Amount, CardDef, CardShape, Effect, Face, Players, SpecIx, TargetSpec, Types,
};
use vellum_engine::chance::{Chance, Random};
use vellum_engine::rng::SplitMix64;
use vellum_engine::{
    CardTable, Choice, Format, GameTable, Observation, Opt, Profile, Replay, Scratch, Seat, Slot,
    State, Step, Zone, ZoneKey, apply, next,
};

static DISCARD: CardDef = CardDef {
    name: "Test Random Discard",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(vellum_engine::card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().target(&TargetSpec::opponent()).effect(
            &Effect::DiscardAtRandom {
                player: Players::Target(SpecIx::new(0)),
                count: Amount::Fixed(2),
            },
        )])],
};

fn with_spell_cast(table: &GameTable) -> State {
    let mut state = State::new(table, 9, Profile::EXACT).unwrap();
    let mut scratch = Scratch::new();
    for _ in 0..100 {
        let Step::Decide(d) = next(&mut state, table, &mut scratch, &mut Replay) else {
            panic!("the game ended before the spell was cast");
        };
        let chosen = (0..d.len())
            .map(|i| Choice(i.try_into().unwrap()))
            .find(|&i| {
                matches!(
                    d.candidates.option(i),
                    Some(Opt::Play | Opt::Keep | Opt::Cast { .. })
                )
            })
            .unwrap_or(Choice(0));
        apply(&mut state, table, &mut scratch, &mut Replay, chosen);
        if !state.stack().is_empty() {
            return state;
        }
    }
    panic!("the seeded game never cast the discard spell");
}

fn resolve(state: &mut State, table: &GameTable, scratch: &mut Scratch) -> Vec<&'static str> {
    for _ in 0..4 {
        let Step::Decide(_) = next(state, table, scratch, &mut Replay) else {
            panic!("the game ended while the spell resolved");
        };
        if state.stack().is_empty() {
            return state
                .graveyard(Seat::P1)
                .iter()
                .map(|&slot| state.definition_name(table, slot))
                .collect();
        }
        apply(state, table, scratch, &mut Replay, Choice(0));
    }
    panic!("the spell did not resolve after both players passed");
}

#[test]
fn random_discard_respects_determinization_and_its_chance_record_replays() {
    static TEST_CARDS: &[&CardDef] = &[&DISCARD];
    static CARDS_WITH_DISCARD: LazyLock<CardTable> =
        LazyLock::new(|| CardTable::overriding(&CARDS, TEST_CARDS));
    let decks = [
        &[(60, DISCARD.name)][..],
        &[(20, names::ISLAND), (20, names::PLAINS), (20, names::SWAMP)][..],
    ];
    let table = GameTable::new(Format::CONSTRUCTED, &CARDS_WITH_DISCARD, decks).unwrap();
    let before = with_spell_cast(&table);
    let hand_slots = before.zone(ZoneKey::Of(Seat::P1, Zone::Hand));
    let hand = || Slot::all().filter(|&slot| hand_slots.contains(slot));
    let observation = Observation::new(&before, Seat::P0);
    assert!(hand().all(|slot| observation.card(slot).is_none()));

    let mut recorded = before;
    let mut scratch = Scratch::new();
    scratch.events.set_chance(Some(Chance::default()));
    let expected = resolve(&mut recorded, &table, &mut scratch);
    let saved = scratch.events.take_chance().unwrap().take();
    assert_eq!(saved.len(), 2);
    assert!(saved.iter().all(|pick| matches!(
        pick,
        Random::Pick {
            owner: Seat::P1,
            ..
        }
    )));

    let mut rng = SplitMix64::new(11);
    let mut replayed = observation.determinize_libraries(&table, &mut rng);
    assert_ne!(replayed.rng(), before.rng());
    let mut chance = Chance::default();
    chance.replay(saved.clone());
    scratch.events.set_chance(Some(chance));
    assert_eq!(resolve(&mut replayed, &table, &mut scratch), expected);
    let mut chance = scratch.events.take_chance().unwrap();
    assert_eq!(chance.take_mismatch(), None);
    assert_eq!(chance.next_recorded(), None);
    assert_eq!(chance.take(), saved);

    let mut outcomes = BTreeSet::new();
    for _ in 0..20 {
        let hypothetical = observation.determinize(&table, &mut rng);
        let owner = Observation::new(&hypothetical, Seat::P1);
        let mut after = hypothetical;
        outcomes.insert(resolve(&mut after, &table, &mut scratch));
        for slot in hand() {
            let seen = Observation::new(&after, Seat::P0).card(slot);
            let discarded = after.object(slot).zone() == Zone::Graveyard;
            assert_eq!(seen, if discarded { owner.card(slot) } else { None });
        }
    }
    assert!(
        outcomes.len() > 1,
        "all determinizations discarded the same cards"
    );
}
