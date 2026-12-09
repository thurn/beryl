//! The benchmark's miniature search (`Settings::miniature`): built through `deep_family_on`
//! without one, the app's opponent plays the moves `deep_family` plays; with one, it deals the
//! worlds it names; and either way each decision's phases add up to the steps it spent.

use crate::common::{mirror, play};
use vellum_engine::{Decision, GameTable, Profile, Scratch, Small, State, observe};
use vellum_search::{
    APP_OPPONENT, Agent, AgentDecision, GameAgent, GreedyAgent, Miniature, Search, deep_family,
    deep_family_on,
};

const WORK: u64 = 20_000;

const MINIATURE: Miniature = Miniature {
    pimc_worlds: 2,
    scoring_worlds: 4,
};

/// Late positions of a greedy mirror game with more than two candidates, for short rollouts.
fn positions(t: &GameTable) -> Vec<(State, Decision)> {
    let mut s = State::new(t, 4, Profile::SMART).unwrap();
    let mut agents = [GreedyAgent::new(t), GreedyAgent::new(t)];
    let mut all = Vec::new();
    play(t, &mut s, &mut Scratch::new(), &mut agents, |s, d| {
        if d.len() > 2 {
            all.push((*s, *d));
        }
    });
    all.split_off(all.len().saturating_sub(12))
}

/// The search behind one decision of `agent` from `s`, if it searched.
fn search(mut agent: Box<dyn GameAgent + Send>, t: &GameTable, s: &State, d: &Decision) -> Option<Search> {
    let mut x = Scratch::new();
    let obs = observe(s, t, &mut x, d.decider);
    Agent::<Small>::choose(&mut *agent, obs, d, AgentDecision(0));
    Agent::<Small>::last_search(&*agent).cloned()
}

/// The searches of the app's opponent from each position: as `deep_family` builds it, and
/// on one thread as `miniature` through `deep_family_on`.
fn searches(miniature: Option<Miniature>) -> Vec<(Option<Search>, Option<Search>)> {
    let t = mirror();
    positions(&t)
        .iter()
        .enumerate()
        .map(|(i, (s, d))| {
            let seed = i as u64;
            let app = search(deep_family(&t, seed, APP_OPPONENT, WORK), &t, s, d);
            let on = deep_family_on(&t, seed, APP_OPPONENT, WORK, 1, miniature);
            (app, search(on, &t, s, d))
        })
        .collect()
}

#[test]
fn without_a_miniature_the_app_opponent_searches_as_deep_family() {
    let searches = searches(None);
    assert!(searches.iter().any(|(app, _)| app.is_some()));
    for (i, (app, on)) in searches.into_iter().enumerate() {
        assert_eq!(app, on, "position {i}");
    }
}

#[test]
fn a_miniature_deals_the_worlds_it_names_and_its_phases_add_up() {
    let (mut pimc, mut turn) = (0, 0);
    for (i, (app, mini)) in searches(Some(MINIATURE)).into_iter().enumerate() {
        for search in [&app, &mini].into_iter().flatten() {
            let phases = search.phases.expect("a long-think search reports its phases");
            assert_eq!(phases.steps(), search.work, "position {i}: {phases:?}");
        }
        let Some(mini) = mini else {
            continue;
        };
        let phases = mini.phases.unwrap();
        if let Some(report) = mini.turn {
            // A turn search that finds a single move worth scoring scores no world.
            assert!(report.worlds <= u64::from(MINIATURE.scoring_worlds), "position {i}");
            turn += usize::from(report.worlds == u64::from(MINIATURE.scoring_worlds));
        } else {
            pimc += 1;
            assert_eq!(phases.worlds, u64::from(MINIATURE.pimc_worlds), "position {i}");
            assert_eq!(mini.visits.len(), app.unwrap().visits.len());
        }
    }
    assert!(pimc > 0 && turn > 0, "{pimc} tree searches, {turn} scored turn searches");
}
