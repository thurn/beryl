//! The benchmark's miniature search (`Settings::miniature`): built through `deep_family_on`
//! without one, the app's opponent plays the moves `deep_family` plays; with one, it deals the
//! worlds it names; and either way each decision's phases add up to the steps it spent.

use crate::common::{pairing, play};
use vellum_cards::CARDS;
use vellum_engine::{
    Decision, GameTable, Profile, Replay, Scratch, Small, State, Step, next, observe,
};
use vellum_scenario::position;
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
fn search(
    mut agent: Box<dyn GameAgent + Send>,
    t: &GameTable,
    s: &State,
    d: &Decision,
) -> Option<Search> {
    let mut x = Scratch::new();
    let obs = observe(s, t, &mut x, d.decider);
    Agent::<Small>::choose(&mut *agent, obs, d, AgentDecision(0));
    Agent::<Small>::last_search(&*agent).cloned()
}

/// The searches of the app's opponent from each position: as `deep_family` builds it, and
/// on one thread as `miniature` through `deep_family_on`.
fn searches(miniature: Option<Miniature>) -> Vec<(Option<Search>, Option<Search>)> {
    let t = pairing(0);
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
fn a_miniature_plants_the_trees_it_names_and_its_phases_add_up() {
    let mut planted = 0;
    for (i, (app, mini)) in searches(Some(MINIATURE)).into_iter().enumerate() {
        for search in [&app, &mini].into_iter().flatten() {
            let phases = search
                .phases
                .expect("a long-think search reports its phases");
            assert_eq!(phases.steps(), search.work, "position {i}: {phases:?}");
        }
        if let Some(mini) = mini.filter(|search| search.turn.is_none()) {
            planted += 1;
            let phases = mini.phases.unwrap();
            assert_eq!(
                phases.worlds,
                u64::from(MINIATURE.pimc_worlds),
                "position {i}"
            );
            assert!(phases.rollout > 0, "position {i}: {phases:?}");
        }
    }
    assert!(planted > 0);
}

/// The turn search scores worlds only with the work to finish lines in its proposal phase,
/// which the late positions of [`positions`] do not give it at [`WORK`].
#[test]
fn a_miniature_scores_the_turn_search_worlds_it_names() {
    let (t, mut s) = position(&CARDS, &crate::turn::OPENING).unwrap();
    let Step::Decide(d) = next(&mut s, &t, &mut Scratch::new(), &mut Replay) else {
        panic!("priority in main");
    };
    let work = 300_000;
    let [full, mini] = [None, Some(MINIATURE)].map(|miniature| {
        let agent = deep_family_on(&t, 11, APP_OPPONENT, work, 1, miniature);
        search(agent, &t, &s, &d).expect("a turn search")
    });
    let worlds = |search: &Search| search.turn.expect("a turn search").worlds;
    assert!(worlds(&full) > u64::from(MINIATURE.scoring_worlds));
    assert_eq!(worlds(&mini), u64::from(MINIATURE.scoring_worlds));
    for search in [&full, &mini] {
        let phases = search.phases.unwrap();
        assert_eq!(phases.steps(), search.work, "{phases:?}");
        assert!(phases.rollout > 0, "{phases:?}");
    }
}
