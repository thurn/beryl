use vellum_card::Prompt;
use vellum_card::prompt::Purpose;

use super::*;
use crate::decision::{Candidates, DecisionKind};
use crate::event::Sink;
use crate::fixed::Fixed;
use crate::ids::{Slot, SlotId};
use crate::profile::Profile;

/// A paused resolution keeps what each player knew at its first pause through every
/// later one, and resuming it gives exactly that back: a run of the body never starts
/// knowing what an earlier run showed after a question.
#[test]
fn resuming_gives_back_what_was_known_at_the_first_pause() {
    let [known, first, second] = [0, 1, 2].map(Slot::from_index);
    let question = Decision {
        player: Seat::P0,
        decider: Seat::P0,
        kind: DecisionKind::Priority,
        candidates: Candidates::Objects(Bitboard::EMPTY),
        prompt: Prompt::new(Purpose::ALL[0]),
        about: Bitboard::EMPTY,
        filter: None,
    };
    let mut s = State::<Small>::empty(Profile::EXACT);
    s.board().set_known(Seat::P0, known, true);
    let began = s.knowledge();

    // Two runs pause, each after a card was shown that the one before had not shown.
    s.pause_resolution(Fixed::default(), 0, question, false);
    s.look(&mut Sink::default(), Seat::P0, Bitboard::single(first));
    s.pause_resolution(Fixed::default(), 0, question, false);
    s.look(&mut Sink::default(), Seat::P1, Bitboard::single(second));
    assert!(s.knows(Seat::P0, first) && s.knows(Seat::P1, second));

    let revealed = s.resume_resolution();
    assert_eq!(revealed, [first, second].into_iter().collect());
    assert!(s.knowledge() == began && s.knows(Seat::P0, known));
    assert_eq!(*s.pending(), Pending::None);

    // With no resolution paused there is nothing to give back.
    s.look(&mut Sink::default(), Seat::P0, Bitboard::single(first));
    s.ask(Pending::Mulligans);
    assert!(s.resume_resolution().is_empty());
    assert!(s.knows(Seat::P0, first));
    assert_eq!(*s.pending(), Pending::None);
}
