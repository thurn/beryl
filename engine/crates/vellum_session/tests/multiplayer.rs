//! Games of more than two (see [CR 800.1](https://yawgatog.com/resources/magic-rules/#R8001)):
//! "A multiplayer game is a game that begins with more than two players." The session plays
//! one agent in each seat the human does not, publishes every seated player's state by side,
//! and keeps publishing the game to a human who has left it.
//!
//! Each seat's deck is a few Islands, so that its player draws from an empty library within a
//! few turns and leaves the game (CR 704.5b): the games end quickly, whatever the agents do.

use vellum_cards::CARDS;
use vellum_cards::names::ISLAND;
use vellum_engine::Seat;
use vellum_session::protocol::{CandidateIndex, LossReason, OutcomeView, Side, Status};
use vellum_session::{Format, Game, PlayerView, SessionId, StartGame, StopsSetting};

const SESSION: SessionId = SessionId(1);

/// How many views a game here plays in at most: it ends long before.
const VIEWS: usize = 5_000;

/// A constructed game of one deck for each of `sizes`, seat `i` playing `sizes[i]` Islands,
/// with greedy agents in every seat but `human`'s.
fn start(sizes: &[u8], human: Option<Seat>) -> StartGame {
    let seats = u8::try_from(sizes.len()).unwrap();
    StartGame {
        seed: 1,
        format: Format::CONSTRUCTED,
        decks: sizes
            .iter()
            .map(|&n| vec![(n, ISLAND.to_owned())])
            .collect(),
        human,
        agents: StartGame::others(seats, human, "greedy"),
        stops: StopsSetting::SMART,
        sideboards: Vec::new(),
    }
}

/// Plays `game` to its end, answering each of the human's decisions with its first candidate,
/// and returns every view it published.
fn play_out(game: &mut Game) -> Vec<PlayerView> {
    let mut views = Vec::new();
    while views.len() < VIEWS {
        if let Some(open) = game.open() {
            game.choose(open.answer(open.id(), CandidateIndex(0)).unwrap());
        }
        match game.next_view() {
            Some(view) => views.push(view),
            None if game.open().is_some() => {}
            None => return views,
        }
    }
    panic!("the game did not end within {VIEWS} views");
}

fn won(view: &PlayerView) -> Option<Side> {
    match &view.status {
        Status::Over {
            outcome: OutcomeView::Win { winner, .. },
        } => Some(*winner),
        _ => None,
    }
}

/// A game every seat of which an agent plays runs to its end, each player but the winner
/// leaving it as their library runs out. Six seats play through the same path as four.
#[test]
fn a_game_of_agents_alone_runs_to_its_end() {
    for sizes in [&[9, 10, 11, 12][..], &[9, 10, 11, 12, 13, 14]] {
        let start = start(sizes, None);
        let mut game = Game::new(&CARDS, &start, SESSION).unwrap();
        assert_eq!(game.human(), None);
        let views = play_out(&mut game);
        let last = views.last().unwrap();
        assert!(won(last).is_some(), "{:?}", last.status);
        assert!(views.iter().all(|v| v.players.seats.len() == sizes.len()));
        let left = last.players.seats.iter().filter(|p| p.left.is_some());
        assert_eq!(left.count(), sizes.len() - 2, "the last loser stays in");
        assert!(
            views
                .iter()
                .all(|v| !matches!(v.status, Status::Deciding { .. })),
            "nobody is asked anything"
        );
        let replay = game.replay();
        assert_eq!(replay.human, None);
        assert_eq!(replay.agents.len(), sizes.len());
    }
}

/// The human in seat 2 of four sees every player, by side in turn order after them: seats 2,
/// 3, 0 and 1. Their libraries tell them apart, seat `i` having dealt `7` of `9 + i` cards.
#[test]
fn a_human_at_a_table_of_four_sees_every_side_in_turn_order() {
    let start = start(&[9, 10, 11, 12], Some(Seat::P2));
    let mut game = Game::new(&CARDS, &start, SESSION).unwrap();
    let view = crate::play::to_human(&mut game);
    let libraries: Vec<usize> = view.players.seats.iter().map(|p| p.library.len()).collect();
    assert_eq!(libraries, [4, 5, 2, 3]);
    let hands: Vec<u8> = view.players.seats.iter().map(|p| p.hand_count).collect();
    assert_eq!(hands, [7; 4]);
    assert!(view.players.seats.iter().all(|p| p.left.is_none()));
}

/// The human, with the smallest library, draws from it empty first and leaves the game. The
/// views go on, telling them they left and why, and ask them nothing, to the game's end.
#[test]
fn a_human_who_lost_watches_the_game_to_its_end() {
    let start = start(&[8, 12, 12, 12], Some(Seat::P0));
    let mut game = Game::new(&CARDS, &start, SESSION).unwrap();
    let views = play_out(&mut game);
    let gone = views
        .iter()
        .position(|v| v.players.you().left.is_some())
        .expect("the human leaves");
    assert!(won(views.last().unwrap()).is_some_and(|w| w != Side::YOU));
    for (i, view) in views[gone..].iter().enumerate() {
        assert_eq!(view.players.you().left, Some(LossReason::Library));
        assert!(
            !matches!(view.status, Status::Deciding { .. }),
            "view {i} after leaving, turn {} {:?}, active {:?}: {:?}",
            view.turn.number,
            view.turn.step,
            view.turn.active,
            match &view.status {
                Status::Deciding { decision } =>
                    format!("{:?} {:?}", decision.kind, decision.prompt.purpose),
                _ => String::new(),
            }
        );
    }
    assert!(
        views.len() > gone + 1,
        "the game goes on after the human left"
    );
}

/// A human who concedes leaves a game of four, which goes on without them; conceding again
/// as they watch stops it.
#[test]
fn a_concession_leaves_the_game_and_a_second_stops_the_watching() {
    let start = start(&[12, 12, 12, 12], Some(Seat::P0));
    let mut game = Game::new(&CARDS, &start, SESSION).unwrap();
    crate::play::to_human(&mut game);
    let left = game.concede().expect("a decision is open");
    assert_eq!(left.players.you().left, Some(LossReason::Concede));
    assert!(!matches!(left.status, Status::Over { .. }));
    assert!(game.open().is_none());
    let watched = game.next_view().expect("the game goes on");
    assert!(!matches!(watched.status, Status::Deciding { .. }));
    let stopped = game.concede().expect("the human watches");
    assert_eq!(stopped.status, Status::Stopped);
    assert!(game.next_view().is_none());
}

/// A game of four resumed from its save part way, its turns' boards checked against the
/// record's for every seat, plays on as it would have.
#[test]
fn a_resumed_game_of_four_plays_on_as_if_never_stopped() {
    let start = start(&[12, 12, 12, 12], None);
    let mut whole = Game::new(&CARDS, &start, SESSION).unwrap();
    for _ in 0..80 {
        let view = whole.next_view().unwrap();
        assert!(won(&view).is_none(), "the game goes on past the save");
    }
    let (mut resumed, _) = Game::from_replay(&CARDS, whole.replay(), SESSION).unwrap();
    let rest = play_out(&mut whole);
    assert!(!rest.is_empty());
    play_out(&mut resumed);
    assert_eq!(resumed.replay().log, whole.replay().log);
    assert_eq!(resumed.state_hash(), whole.state_hash());
}

/// The AI seats of a game of more than two answer within a time limit, one second at the
/// default effort and from a quarter of a second to four at the effort slider's ends, while
/// a game of two keeps its agent's step budget.
#[test]
fn ai_seats_of_a_pod_search_to_a_deadline() {
    use std::time::Duration;
    use vellum_search::{CHAMPION, DEEP_WORK, Effort, champion_at};
    let at = |sizes: &[u8], agent: &str| {
        let mut start = start(sizes, Some(Seat::P0));
        start.agents = StartGame::others(start.seats(), Some(Seat::P0), agent);
        let game = Game::new(&CARDS, &start, SESSION).unwrap();
        game.efforts()
    };
    assert_eq!(
        at(&[20, 20], CHAMPION),
        vec![(Seat::P1, Effort::Steps(DEEP_WORK))]
    );
    let pod = at(&[20; 4], CHAMPION);
    assert_eq!(pod.len(), 3);
    assert!(
        pod.iter()
            .all(|&(_, e)| e == Effort::Deadline(Duration::from_secs(1))),
        "{pod:?}"
    );
    let least = at(&[20; 4], &champion_at(2_000_000));
    assert_eq!(least[0].1, Effort::Deadline(Duration::from_millis(250)));
    let most = at(&[20; 4], &champion_at(40_000_000));
    assert_eq!(most[0].1, Effort::Deadline(Duration::from_secs(4)));
}

/// The start screen asks for its first agent, the adaptive opponent, at the slider's work. A
/// duel plays it under that name. A game of more than two plays the opponent it played before,
/// the original one at the same work, whose seats keep their time limits, and a request that
/// names the original opponent gets it in a duel too.
#[test]
fn a_default_request_resolves_to_its_opponent_by_seat_count() {
    use vellum_search::{ADAPTIVE, CHAMPION, DEEP_WORK, SLIDER_WORK, champion_at};
    use vellum_session::ai::opponent;
    let request =
        |agent: &str, opponents: Option<u8>, work: Option<u64>| vellum_session::StartRequest {
            format: None,
            opponents,
            agent: agent.to_owned(),
            seed: Some(1),
            fair: false,
            deck: vellum_protocol::RANDOM_DECK.to_owned(),
            opponent_deck: None,
            work,
        };
    assert_eq!(
        opponent(&request(ADAPTIVE, None, Some(DEEP_WORK))),
        ADAPTIVE
    );
    assert_eq!(opponent(&request(ADAPTIVE, Some(1), None)), ADAPTIVE);
    let [least, most] = SLIDER_WORK;
    assert_eq!(
        opponent(&request(ADAPTIVE, None, Some(least))),
        "adaptive-v1@2M"
    );
    assert_eq!(
        opponent(&request(ADAPTIVE, None, Some(most))),
        "adaptive-v1@40M"
    );
    assert_eq!(
        opponent(&request(CHAMPION, None, Some(most))),
        champion_at(most)
    );
    assert_eq!(
        opponent(&request(ADAPTIVE, Some(3), Some(DEEP_WORK))),
        CHAMPION
    );
    assert_eq!(
        opponent(&request(ADAPTIVE, Some(3), Some(least))),
        champion_at(least)
    );
    assert_eq!(
        vellum_session::ai::effort(&opponent(&request(ADAPTIVE, Some(3), Some(least))), 4),
        vellum_search::Effort::Deadline(std::time::Duration::from_millis(250))
    );
    assert_eq!(
        vellum_session::ai::effort(ADAPTIVE, 2),
        vellum_search::Effort::Steps(DEEP_WORK)
    );
}
