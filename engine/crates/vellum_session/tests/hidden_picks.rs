//! What each player sees of a hidden pick while the other player still has to pick
//! ([CR 101.4a]): "If an effect has each player choose a card in a hidden zone, such as their
//! hand or library, those cards may remain face down as they're chosen." Matching Arena, the
//! picker's view marks their own chosen card while it stays in hand, and the other player's
//! view does not mark which opposing slot was chosen.
//!
//! [CR 101.4a]: https://yawgatog.com/resources/magic-rules/#R1014a

use crate::common::fixtures::SHOW_AND_TELL;
use crate::play::Play;

use vellum_cards::{CARDS, names};
use vellum_engine::{Observation, Seat};
use vellum_session::protocol::{Candidate, Moment, ObjectView, Side, ZoneName, player_view};
use vellum_session::{CandidateIndex, Status, StopsSetting};

fn picked(view: impl IntoIterator<Item = ObjectView>) -> Vec<ObjectView> {
    view.into_iter().filter(|o| o.hidden_pick).collect()
}

#[test]
fn a_hidden_pick_is_marked_only_for_its_picker() {
    let mut seen = None;
    vellum_scenario::visit(&CARDS, SHOW_AND_TELL, |t, s, d| {
        if d.decider != Seat::P1 || seen.is_some() {
            return;
        }
        let view = |viewer| {
            let moment = Moment::Thinking {
                resolving: None,
                decision: None,
            };
            let obs = Observation::new(s, viewer);
            picked(player_view(t, obs, moment, StopsSetting::SMART, &[]).objects)
        };
        seen = Some([view(Seat::P0), view(Seat::P1)]);
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let [mine, theirs] = seen.expect("player 1's pick");
    assert_eq!(mine.len(), 1, "the picker's view marks their pick");
    assert!(
        theirs.is_empty(),
        "the other player's view must not identify the opposing pick: {theirs:?}"
    );
    assert_eq!(mine[0].zone, ZoneName::Hand);
    assert_eq!(mine[0].name.as_deref(), Some(names::GRISELBRAND));
}

/// A session's view while the other player picks is drawn from the position the paused
/// resolution shows, whose own state holds no record of the picks: it must still mark the one
/// made.
#[test]
fn a_session_marks_the_humans_hidden_pick_while_the_opponent_picks() {
    let mut play = Play::scenario(SHOW_AND_TELL);
    play.choose(|c| matches!(c, Candidate::Cast { .. }));
    while play.decision().kind == vellum_session::protocol::Kind::Priority {
        play.choose(|c| *c == Candidate::Pass);
    }
    let griselbrand = play.named(names::GRISELBRAND, ZoneName::Hand, Side::YOU)[0];
    let decision = play.decision();
    let index = (decision.candidates.iter())
        .position(|c| c.option == Candidate::Object { slot: griselbrand })
        .expect("Griselbrand among the candidates");
    let answer = (play.game)
        .answer(decision.id, CandidateIndex(index as u16))
        .unwrap();
    play.game.choose(answer);
    let thinking: Vec<_> = std::iter::from_fn(|| play.game.next_view())
        .filter(|v| matches!(v.status, Status::Thinking))
        .map(|v| picked(v.objects))
        .collect();
    assert!(
        thinking.iter().any(|picks| picks.len() == 1
            && picks[0].slot == griselbrand
            && picks[0].zone == ZoneName::Hand),
        "a view while the opponent picks marks Griselbrand: {thinking:?}"
    );
}
