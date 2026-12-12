//! A paused resolution replays the card it picked at random, in every determinization.
//!
//! Crabomination's trigger exiles a card at random from the opponent's hand and offers to
//! cast it. Once its controller casts that card, the resolution pauses again at the card's
//! first question. A search's sampled game draws from other random streams, so running the
//! resolution again there used to pick another card from the hand: the stored question then
//! described one card and the recorded answers another, and answering it panicked.

use vellum_cards::{CARDS, names};
use vellum_engine::rng::SplitMix64;
use vellum_engine::{
    Choice, Decision, DecisionKind, GameTable, Observation, Opt, Profile, Replay, Scratch, Seat,
    State, Step, Zone, apply, next,
};
use vellum_scenario::{P0, P1, Scenario, position};

/// P0's next decision, playing on with the first option for every other decision, after
/// first casting Crabomination where P0 may.
fn until(t: &GameTable, s: &mut State, x: &mut Scratch, kind: DecisionKind) -> Decision {
    for _ in 0..50 {
        let Step::Decide(d) = next(s, t, x, &mut Replay) else {
            panic!("the game ended");
        };
        if d.kind == kind {
            return d;
        }
        let cast = (0..d.len())
            .map(|i| Choice(i.try_into().unwrap()))
            .find(|&c| {
                matches!(d.candidates.option(c), Some(Opt::Cast { slot, .. })
                if s.definition_name(t, slot) == names::CRABOMINATION)
            });
        apply(s, t, x, &mut Replay, cast.unwrap_or(Choice(0)));
    }
    panic!("no {kind:?} decision came");
}

#[test]
fn a_paused_resolution_replays_its_random_pick_in_every_determinization() {
    let scenario = Scenario::new("Crabomination exiles a spell from the hand at random")
        .battlefield(P0, &[names::SWAMP; 6])
        .hand(P0, &[names::CRABOMINATION])
        .battlefield(P1, &[names::GRIZZLY_BEARS])
        .hand(P1, &[names::LIGHTNING_BOLT, names::MYSTIC_CONFLUENCE])
        .library(P1, &[names::GRIZZLY_BEARS, names::GRIZZLY_BEARS]);
    let (t, mut s) = position(&CARDS, &scenario).unwrap();
    s.set_profile(Profile::SMART);
    let mut x = Scratch::new();

    // The trigger pauses at the cast offer. P0 casts the card exiled from P1's hand.
    let offer = until(&t, &mut s, &mut x, DecisionKind::CastOffer);
    let from_hand = (0..offer.len())
        .map(|i| Choice(i.try_into().unwrap()))
        .find(|&c| match offer.candidates.option(c) {
            Some(Opt::Object(slot) | Opt::Cast { slot, .. }) => {
                let name = s.definition_name(&t, slot);
                name == names::LIGHTNING_BOLT || name == names::MYSTIC_CONFLUENCE
            }
            _ => false,
        })
        .expect("the offer holds the card exiled from the hand");
    apply(&mut s, &t, &mut x, &mut Replay, from_hand);
    let Step::Decide(question) = next(&mut s, &t, &mut x, &mut Replay) else {
        panic!("the game ended");
    };
    assert_eq!(question.player, Seat::P0);
    assert!(
        s.pending().paused().is_some(),
        "the trigger is still resolving"
    );

    let Some(Opt::Object(cast) | Opt::Cast { slot: cast, .. }) = offer.candidates.option(from_hand)
    else {
        unreachable!("the answer names a card");
    };
    assert!(
        s.knows(Seat::P0, cast),
        "P0 saw the card exiled from the hand"
    );

    // Each sampled game from P0's view asks the same question. Answering it runs the
    // resolution again from its start, which casts the same card: its last target, past the
    // two answers a modal spell's first question has, would panic as a mode.
    let last = Choice((question.len() - 1).try_into().unwrap());
    let mut rng = SplitMix64::new(7);
    for _ in 0..20 {
        let mut sampled = Observation::new(&s, Seat::P0).determinize(&t, &mut rng);
        assert_eq!(
            sampled.definition_name(&t, cast),
            s.definition_name(&t, cast)
        );
        let Step::Decide(d) = next(&mut sampled, &t, &mut x, &mut Replay) else {
            panic!("the sampled game ended");
        };
        assert_eq!(d, question);
        apply(&mut sampled, &t, &mut x, &mut Replay, last);
        assert_eq!(sampled.object(cast).zone(), Zone::Stack, "the card is cast");
    }
}
