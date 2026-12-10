//! A player who may look at the top card of their library any time (Augur of Autumn) knows
//! it, so a search's determinization from that player's view keeps the card where it is.

use vellum_cards::{CARDS, names};
use vellum_engine::event::Sink;
use vellum_engine::rng::SplitMix64;
use vellum_engine::zone::Place;
use vellum_engine::{
    Choice, Format, GameTable, Observation, Opt, Profile, Replay, Scratch, Seat, State, Step, Zone,
    apply, next,
};

/// Advances a new game to its first decision after the mulligans.
fn after_mulligans(table: &GameTable) -> (State, Scratch) {
    let mut state = State::new(table, 3, Profile::EXACT).unwrap();
    let mut scratch = Scratch::new();
    for _ in 0..20 {
        let Step::Decide(d) = next(&mut state, table, &mut scratch, &mut Replay) else {
            panic!("the game ended before it began");
        };
        let chosen = (0..d.len())
            .map(|i| Choice(i.try_into().unwrap()))
            .find(|&i| matches!(d.candidates.option(i), Some(Opt::Play | Opt::Keep)));
        let Some(chosen) = chosen else {
            return (state, scratch);
        };
        apply(&mut state, table, &mut scratch, &mut Replay, chosen);
    }
    panic!("the mulligans never ended");
}

#[test]
fn determinization_keeps_a_top_card_its_owner_may_look_at() {
    let deck = &[
        (4, names::AUGUR_OF_AUTUMN),
        (24, names::FOREST),
        (16, names::GRIZZLY_BEARS),
        (16, names::CENTAUR_COURSER),
    ][..];
    let table = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let (mut state, mut scratch) = after_mulligans(&table);
    let me = Seat::P0;
    let top = |state: &State| *state.library(me).last().unwrap();
    let (first, second) = (top(&state), state.library(me)[state.library(me).len() - 2]);
    let mut rng = SplitMix64::new(5);

    // Unknown, the top card is dealt again with the rest of the library.
    assert!(!state.knows(me, first));
    let names = |state: &State, rng: &mut SplitMix64| {
        let hypothetical = Observation::new(state, me).determinize(&table, rng);
        (
            hypothetical.definition_name(&table, first),
            hypothetical.definition_name(&table, second),
        )
    };
    let unknown: Vec<_> = (0..20).map(|_| names(&state, &mut rng)).collect();
    assert!(unknown.iter().any(|&(top, _)| top != unknown[0].0));

    // With Augur of Autumn on the battlefield, the next decision shows its controller the top.
    let augur = *(state.library(me).iter())
        .find(|&&slot| {
            state.definition_name(&table, slot) == names::AUGUR_OF_AUTUMN && slot != first
        })
        .unwrap();
    state
        .move_object(&mut Sink::off(), augur, Zone::Battlefield, Place::Top)
        .unwrap();
    let Step::Decide(_) = next(&mut state, &table, &mut scratch, &mut Replay) else {
        panic!("the game ended");
    };
    assert_eq!(top(&state), first);
    assert!(state.knows(me, first));
    assert!(!state.knows(Seat::P1, first));
    let card = state.definition_name(&table, first);
    let known: Vec<_> = (0..20).map(|_| names(&state, &mut rng)).collect();
    assert!(known.iter().all(|&(top, _)| top == card), "{known:?}");
    // The card under it is still unknown and still dealt again.
    assert!(known.iter().any(|&(_, under)| under != known[0].1));
}
