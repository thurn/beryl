//! Fair deals: the seed [`fair_seed`] picks for a start request.

use std::time::Duration;

use vellum_card_names::decks;
use vellum_cards::CARDS;
use vellum_engine::rng::SplitMix64;
use vellum_session::fair::{Fairness, fair_seed};
use vellum_session::protocol::Side;
use vellum_session::{Seat, StartGame, StopsSetting};

fn start(seed: u64) -> StartGame {
    let deck = decks::owned(decks::test_deck(seed).list);
    StartGame {
        format: vellum_session::Format::CONSTRUCTED,
        seed,
        decks: vec![deck.clone(), deck],
        human: Some(Seat::P0),
        agents: StartGame::others(2, Some(Seat::P0), "greedy"),
        stops: StopsSetting::SMART,
        sideboards: Vec::new(),
    }
}

fn shared_start(seed: u64) -> StartGame {
    vellum_session::start_game("forgetful-fish", "greedy", seed).unwrap()
}

const SMALL: Fairness = Fairness {
    deals: 6,
    playouts: 8,
    limit: None,
};

#[test]
fn the_same_seed_picks_the_same_deal() {
    let a = fair_seed(&CARDS, &start(7), SMALL).unwrap();
    assert_eq!(a, fair_seed(&CARDS, &start(7), SMALL).unwrap());
}

#[test]
fn a_shared_deck_start_picks_the_same_candidate_for_a_seed() {
    let start = shared_start(7);
    let mut stream = SplitMix64::new(start.seed);
    let seeds: Vec<u64> = (0..SMALL.deals).map(|_| stream.next_u64()).collect();
    let picked = fair_seed(&CARDS, &start, SMALL).unwrap();
    assert!(seeds.contains(&picked));
    assert_eq!(picked, fair_seed(&CARDS, &shared_start(7), SMALL).unwrap());
    // Confirm the judge actually distinguishes deals rather than tying every candidate on stalls.
    let varied = (0..6u64).any(|seed| {
        let first = SplitMix64::new(seed).next_u64();
        fair_seed(&CARDS, &shared_start(seed), SMALL).unwrap() != first
    });
    assert!(varied, "expected shared-deck playouts to distinguish deals");
}

#[test]
fn every_deck_on_the_start_screen_gets_a_fair_deal() {
    // Fair deal is on by default, and its playouts of a Lands deck dealt in the Large layout
    // reached a payment with more than 16 kinds of mana source. A table sized for Small's 16
    // overflowed, the playout thread panicked, and the start screen said "Dealing…" for good.
    // Every start-screen deck now fits Small, so the Lands mirror with 40 more Forests, 101
    // cards a deck, keeps a Large game in the test.
    let few = Fairness {
        deals: 4,
        playouts: 8,
        limit: None,
    };
    for choice in vellum_protocol::DECKS.iter().filter(|c| c.format.is_none()) {
        let start = vellum_session::start_game(choice.key, "greedy", 11).unwrap();
        assert!(
            fair_seed(&CARDS, &start, few).is_ok(),
            "{} has no fair deal",
            choice.title
        );
    }
    let mut lands = vellum_session::start_game("legacy-lands", "greedy", 11).unwrap();
    for deck in &mut lands.decks {
        deck.push((40, "Forest".to_owned()));
    }
    assert!(
        fair_seed(&CARDS, &lands, few).is_ok(),
        "the 101-card Lands mirror has no fair deal"
    );
}

/// The candidates are the first `deals` numbers of the starting seed's random stream, so the
/// pick is one of them, and with one deal to judge it is the first.
#[test]
fn the_pick_is_one_of_the_candidates_drawn_from_the_starting_seed() {
    let start = start(11);
    let mut stream = SplitMix64::new(start.seed);
    let seeds: Vec<u64> = (0..SMALL.deals).map(|_| stream.next_u64()).collect();
    let picked = fair_seed(&CARDS, &start, SMALL).unwrap();
    assert!(seeds.contains(&picked));
    let one = Fairness {
        deals: 1,
        playouts: 4,
        limit: None,
    };
    assert_eq!(fair_seed(&CARDS, &start, one).unwrap(), seeds[0]);
}

/// Without a limit, the playouts run in rounds but each deal keeps its own random stream and
/// points between them, so the seed kept is the one the judge kept when it played each deal's
/// playouts in one run. These seeds were recorded from that judge, then again once judging
/// left out the candidates whose opening has a mulligan, which comes before any playout.
#[test]
fn judging_in_rounds_keeps_the_seed_judging_in_one_run_kept() {
    let fairness = Fairness {
        deals: 6,
        playouts: 120,
        limit: None,
    };
    assert_eq!(
        fair_seed(&CARDS, &start(7), fairness).unwrap(),
        8_346_079_845_500_723_674
    );
    assert_eq!(
        fair_seed(&CARDS, &shared_start(7), fairness).unwrap(),
        16_616_101_746_815_609_346
    );
}

/// A limit already reached when judging begins still plays one round of 50 playouts a deal,
/// then stops: the pick is one of the candidates and is the pick of a judge asked for exactly
/// 50 playouts, however many playouts were asked for.
#[test]
fn a_limit_reached_at_once_still_judges_one_round() {
    let start = start(7);
    let mut stream = SplitMix64::new(start.seed);
    let seeds: Vec<u64> = (0..6).map(|_| stream.next_u64()).collect();
    let rushed = Fairness {
        deals: 6,
        playouts: 1_000_000,
        limit: Some(Duration::ZERO),
    };
    let one_round = Fairness {
        deals: 6,
        playouts: 50,
        limit: None,
    };
    let picked = fair_seed(&CARDS, &start, rushed).unwrap();
    assert!(seeds.contains(&picked));
    assert_eq!(picked, fair_seed(&CARDS, &start, one_round).unwrap());
}

/// Whether some player takes a regular mulligan when the rollout policy plays the opening of
/// `start`'s deal up to the first turn. A free mulligan keeps seven and is not counted.
fn opening_mulligans(start: &StartGame) -> bool {
    use vellum_engine::{GameTable, Layout, Scratch, State};
    use vellum_search::{RolloutPolicy, rollout_to};
    use vellum_session::perturb::Dealt;

    fn any<L: Layout>(table: &GameTable, state: &State<L>) -> bool {
        let mut s = state.clone();
        let policy = RolloutPolicy::new(table);
        let _ = rollout_to(&mut s, table, &mut Scratch::new(), &policy, 1);
        s.players().any(|seat| s.player(seat).mulligans() > 0)
    }
    let (table, dealt) = vellum_session::ReplayFile::dealt(start)
        .setup(&CARDS)
        .unwrap();
    match &dealt {
        Dealt::Small(s) => any(&table, s),
        Dealt::Large(s) => any(&table, s),
    }
}

/// A player reported mulliganing to five with Fair deal on. An even game is not enough: Fair
/// deal judges only the candidates whose opening has no mulligan for either player, so the
/// deal it picks has one, on every start here, though some of these starts' candidates would
/// have had a player mulligan. The report's Eldrazi deck, and the shared-deck format.
#[test]
fn a_fair_deal_lets_both_players_keep_seven() {
    let fairness = Fairness {
        deals: 8,
        playouts: 8,
        limit: None,
    };
    let starts = (1..=6u64)
        .map(|seed| vellum_session::start_game("legacy-eldrazi-aggro", "greedy", seed).unwrap())
        .chain((1..=3u64).map(shared_start));
    let mut any_candidate_mulligans = false;
    for start in starts {
        let mut stream = SplitMix64::new(start.seed);
        for _ in 0..fairness.deals {
            let candidate = StartGame {
                seed: stream.next_u64(),
                ..start.clone()
            };
            any_candidate_mulligans |= opening_mulligans(&candidate);
        }
        let picked = StartGame {
            seed: fair_seed(&CARDS, &start, fairness).unwrap(),
            ..start.clone()
        };
        assert!(
            !opening_mulligans(&picked),
            "seed {}: the fair deal {} has a mulligan",
            start.seed,
            picked.seed
        );
    }
    assert!(
        any_candidate_mulligans,
        "expected some candidate whose opening has a mulligan"
    );
}

/// Whether `view` names a card in its opponent's hand that the opponent has not revealed. The
/// only reveal before the first turn is the shared-deck format's free mulligan, which shows the
/// hand to the other player so they can see that it qualifies.
fn names_hidden_card(view: &vellum_session::PlayerView) -> bool {
    use vellum_session::protocol::{Declaration, ZoneName};
    let revealed = view.players.at(Side::OPPONENT).mulligan == Declaration::WillFreeMulligan;
    !revealed
        && view.objects.iter().any(|o| {
            o.zone == ZoneName::Hand
                && o.owner == vellum_session::protocol::Side::OPPONENT
                && o.name.is_some()
        })
}

/// Plays the opening of `deck`'s game of `seed` through the session, each seat keeping or
/// taking the first candidate, and returns whether either seat's view before the first turn named
/// a card in the other seat's hand that it had not revealed, and whether the opponent of either
/// seat took a free mulligan.
fn opening_views(deck: &str, seed: u64) -> (bool, bool) {
    use std::sync::mpsc::channel;

    use vellum_session::{CandidateIndex, Sessions, Status};

    let (sent, updates) = channel();
    let (sent_across, across) = channel();
    let sessions = Sessions::new(&CARDS, None, move |u| sent.send(u).unwrap())
        .with_across(move |u| sent_across.send(u).unwrap());
    let start = vellum_session::start_game(deck, "greedy", seed).unwrap();
    sessions.start_game(&start, None).unwrap();
    let (mut leaked, mut free) = (false, false);
    loop {
        let update = updates
            .recv_timeout(Duration::from_secs(120))
            .expect("the session emitted no view within the hang limit");
        let views = std::iter::once(update.view).chain(across.try_iter().map(|u| u.view));
        let mut decision = None;
        for view in views {
            leaked |= names_hidden_card(&view);
            free |= view.players.at(Side::OPPONENT).mulligan
                == vellum_session::protocol::Declaration::WillFreeMulligan;
            if view.turn.number > 0 {
                return (leaked, free);
            }
            if let Status::Deciding { decision: d } = &view.status {
                decision = decision.or(Some(d.id));
            }
        }
        if let Some(id) = decision {
            sessions.choose(id, CandidateIndex(0)).unwrap();
        }
    }
}

/// A fair deal only picks the seed ([`fair_seed`]), so a fair game's opening is an ordinary
/// seeded game's. Neither seat's view of the opening names a card in the other seat's hand,
/// in a shared-deck game or a game with two libraries, except the hand of a player who took a
/// free mulligan, which the shared-deck format reveals. The shared-deck seeds include one
/// (13311631893818503597, the deal of an in-app report that took the reveal for a leak) where
/// the starting player's hand has no land and the free mulligan is taken.
#[test]
fn no_opening_view_names_a_card_the_other_seat_has_not_revealed() {
    let mut any_free = false;
    for seed in [13_311_631_893_818_503_597, 1, 2, 3] {
        let (leaked, free) = opening_views("forgetful-fish", seed);
        assert!(
            !leaked,
            "forgetful-fish seed {seed}: a hidden hand card was named"
        );
        any_free |= free;
    }
    assert!(
        any_free,
        "expected a shared-deck seed whose opening has a free mulligan"
    );
    for seed in [1, 2, 3] {
        let (leaked, free) = opening_views(
            decks::TEST_DECKS[seed as usize % decks::TEST_DECKS.len()],
            seed,
        );
        assert!(
            !leaked,
            "constructed seed {seed}: a hidden hand card was named"
        );
        assert!(!free, "a two-library game offers no free mulligan");
    }
}
