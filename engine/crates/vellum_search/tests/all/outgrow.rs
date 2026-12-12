//! A search on a `Small` game scores an action whose result `Small` cannot hold as the game
//! goes on in `Large`, as a session's game would, and not as a stalled draw.
//!
//! Illusionary Mask's activation records the mana spent on X, which only `Large` holds, so
//! every line through it runs out of `Small`'s room at once. Here it is the one way to win:
//! Dandân cast face up can't attack an opponent who controls no Island, but cast face down
//! with the Mask it attacks as a 2/2, is turned face up as it would deal combat damage, and
//! deals its 4 to an opponent at 4 life.

use vellum_cards::{CARDS, names};
use vellum_engine::{
    Choice, Decision, DecisionKind, GameTable, Large, Opt, Outcome, Profile, Replay, Scratch,
    StallReason, State, Step, TurnStep, apply, next, observe, state::CounterKind,
};
use vellum_scenario::{P0, P1, Permanent, Scenario, position};
use vellum_search::{Agent, AgentDecision, Budget, Family, LongSearch, Mcts, Settings, Sight};

const ISLAND: &str = names::ISLAND;
const PLAINS: &str = names::PLAINS;
/// P0 draws one card next turn and none after, so a Dandân that is not cast this turn
/// never attacks before P0 loses for drawing from an empty library.
const ONE_ISLAND: &[&str] = &[ISLAND];
/// The opponent draws no Island, so Dandân may never attack face up. From twenty cards the
/// opponent never runs out; from one, they lose on turn 8 for drawing from an empty library,
/// before P0 would on turn 9.
const PLAINS_20: &[&str] = &[PLAINS; 20];
const PLAINS_1: &[&str] = &[PLAINS];

/// P0's permanents: the Mask and two Islands, the mana Dandân's cost needs spent on X.
const BATTLEFIELD: &[Permanent] = &[
    Permanent::new(names::ILLUSIONARY_MASK),
    Permanent::new(ISLAND),
    Permanent::new(ISLAND),
];

/// The position: on P0's turn 5 the face-down Dandân can attack on turn 7 and win.
const fn mask(opponent_library: &'static [&'static str]) -> Scenario {
    Scenario::new("Illusionary Mask wins soonest")
        .at(5, P0, TurnStep::PrecombatMain)
        .permanents(P0, BATTLEFIELD)
        .hand(P0, &[names::DANDAN])
        .library(P0, ONE_ISLAND)
        .life(P1, 4)
        .library(P1, opponent_library)
}

/// The position and P0's priority decision in it.
fn arrange(scenario: &Scenario) -> (GameTable, State, Decision) {
    let (t, mut s) = position(&CARDS, scenario).unwrap();
    s.set_profile(Profile::SMART);
    let Step::Decide(d) = next(&mut s, &t, &mut Scratch::new(), &mut Replay) else {
        panic!("the game ended");
    };
    assert_eq!((d.player, d.kind), (P0, DecisionKind::Priority));
    (t, s, d)
}

/// Whether the agent `new` makes activates the Mask at P0's priority in `scenario`.
fn activates<A: Agent>(scenario: &Scenario, new: impl FnOnce(&GameTable) -> A) -> bool {
    let (t, s, d) = arrange(scenario);
    let mut agent = new(&t);
    let mut x = Scratch::new();
    let obs = observe(&s, &t, &mut x, P0);
    let c = agent.choose(obs, &d, AgentDecision(0));
    matches!(d.candidates.option(c), Some(Opt::Activate { slot, .. })
        if s.copiable(slot).name(&t) == names::ILLUSIONARY_MASK)
}

/// Only the Mask wins. A line through it scored as a stalled draw ties with passing, after
/// which the rollout activates the Mask next turn and stalls just the same.
#[test]
fn mcts_activates_illusionary_mask_where_only_it_wins() {
    let budget = Budget {
        iterations: 60,
        trees: 1,
        parallel: false,
    };
    assert!(activates(&mask(PLAINS_20), |t| Mcts::new(
        t,
        Sight::Omniscient,
        budget,
        3
    )));
}

/// Every line wins, and the Mask's a turn sooner, which the long search's discount for
/// each turn rewards. A line through it scored as a stalled draw loses to the others.
#[test]
fn the_long_search_activates_illusionary_mask_where_it_wins_soonest() {
    let settings = Settings {
        family: "pimc4/omniscient/rollout/tuned".parse::<Family>().unwrap(),
        work: 200_000,
        threads: 1,
        miniature: None,
    };
    assert!(activates(&mask(PLAINS_1), |t| LongSearch::new(
        t, settings, 3
    )));
}

/// P0's permanents for the Shahrazad turn search: two Plains for `{W}{W}`.
const SHAHRAZAD_BATTLEFIELD: &[Permanent] = &[Permanent::new(PLAINS), Permanent::new(PLAINS)];
/// Eight cards in P0's library so P0 draws a full opening hand in the subgame while P1
/// (`PLAINS_1`) loses the subgame immediately for having fewer than seven cards.
const EIGHT_PLAINS: &[&str] = &[PLAINS; 8];

/// On P0's turn 5, P1 is at 1 life with one card in library: passing wins on turn 8 when P1
/// draws from an empty library, while Shahrazad starts a subgame that P1 loses immediately
/// (halving 1 life rounded up to 0) and wins on turn 5. A subgame only fits in `Large`.
const fn shahrazad() -> Scenario {
    Scenario::new("Shahrazad wins immediately")
        .at(5, P0, TurnStep::PrecombatMain)
        .permanents(P0, SHAHRAZAD_BATTLEFIELD)
        .hand(P0, &[names::SHAHRAZAD])
        .library(P0, EIGHT_PLAINS)
        .life(P1, 1)
        .library(P1, PLAINS_1)
}

/// P0's permanents when Shahrazad is on top of the library: two Plains for `{W}{W}` and a
/// Strip Mine whose activation can destroy one of P0's own Plains, making Shahrazad uncastable.
const ROLLOUT_SHAHRAZAD_BATTLEFIELD: &[Permanent] = &[
    Permanent::new(PLAINS),
    Permanent::new(PLAINS),
    Permanent::new(names::STRIP_MINE),
];
/// Shahrazad on top (drawn on turn 7 during the scoring rollout), followed by eight Plains so
/// P0 has a full opening hand in the subgame.
const SHAHRAZAD_ON_TOP: &[&str] = &[
    names::SHAHRAZAD,
    PLAINS,
    PLAINS,
    PLAINS,
    PLAINS,
    PLAINS,
    PLAINS,
    PLAINS,
    PLAINS,
];
const PLAINS_2: &[&str] = &[PLAINS; 2];

/// On P0's turn 5, nothing outgrows `Small` during the turn itself (`propose` and `finish`
/// stay in `Small`). Passing lets P0 draw and cast Shahrazad on turn 7 during `reward`'s
/// rollout (winning on turn 7); destroying a Plains with Strip Mine prevents Shahrazad and
/// wins on turn 10 when P1 decks out. Without widening the scoring rollout, passing stalls
/// and scores 0.5, so the search destroys its own Plains instead of passing.
const fn rollout_shahrazad() -> Scenario {
    Scenario::new("Shahrazad drawn in the scoring rollout wins soonest")
        .at(5, P0, TurnStep::PrecombatMain)
        .permanents(P0, ROLLOUT_SHAHRAZAD_BATTLEFIELD)
        .library(P0, SHAHRAZAD_ON_TOP)
        .life(P1, 1)
        .library(P1, PLAINS_2)
}

/// The turn search (`turnbudget72`, used by the Deep Searcher) widens into `Large` when a
/// line enters a subgame during the turn: without widening, Shahrazad stalls and scores as a
/// draw (0.5), losing to passing (which wins on turn 8).
#[test]
fn the_turn_search_casts_shahrazad_where_it_wins_soonest() {
    let settings = Settings {
        family: "turnbudget72/omniscient/rollout/tuned"
            .parse::<Family>()
            .unwrap(),
        work: 200_000,
        threads: 1,
        miniature: None,
    };
    let (t, s, d) = arrange(&shahrazad());
    let mut agent = LongSearch::new(&t, settings, 3);
    let mut x = Scratch::new();
    let obs = observe(&s, &t, &mut x, P0);
    let c = agent.choose(obs, &d, AgentDecision(0));
    assert!(
        matches!(d.candidates.option(c), Some(Opt::Cast { slot, .. })
        if s.copiable(slot).name(&t) == names::SHAHRAZAD)
    );
}

/// The turn search widens into `Large` when `reward`'s scoring rollout outgrows `Small` after
/// the turn itself finished in `Small`: without widening, passing stalls in the rollout on
/// turn 7 and scores 0.5, losing to destroying a Plains with Strip Mine.
#[test]
fn the_turn_search_widens_when_a_scoring_rollout_outgrows_small() {
    let settings = Settings {
        family: "turnbudget72/omniscient/rollout/tuned"
            .parse::<Family>()
            .unwrap(),
        work: 200_000,
        threads: 1,
        miniature: None,
    };
    let (t, s, d) = arrange(&rollout_shahrazad());
    let mut agent = LongSearch::new(&t, settings, 3);
    let mut x = Scratch::new();
    let obs = observe(&s, &t, &mut x, P0);
    let c = agent.choose(obs, &d, AgentDecision(0));
    assert_eq!(d.candidates.option(c), Some(Opt::Pass));
}

/// P0's permanents for the power-overflow test: a Plains for `{W}` and a 2/2 White Knight
/// that the test starts with 125 +1/+1 counters (127/127, one point below `i8::MAX` overflow).
const OVERFLOW_BATTLEFIELD: &[Permanent] =
    &[Permanent::new(PLAINS), Permanent::new(names::WHITE_KNIGHT)];

/// On P0's turn 5, P1 is at 128 life and P0's library is empty. Casting Holy Strength on the
/// 127/127 White Knight raises its power to 128 (overflowing `Small`'s `i8` power and widening
/// into `Large`), letting it deal lethal combat damage this turn. Passing leaves P1 at 1 life
/// and P0 loses on their next draw step.
const fn power_overflow() -> Scenario {
    Scenario::new("Holy Strength overflows Small power and wins in Large")
        .at(5, P0, TurnStep::PrecombatMain)
        .permanents(P0, OVERFLOW_BATTLEFIELD)
        .hand(P0, &[names::HOLY_STRENGTH])
        .library(P0, &[])
        .life(P1, 128)
        .library(P1, PLAINS_20)
}

#[test]
fn mcts_widens_into_large_when_pumping_power_past_small_width() {
    let (t, mut s) = position(&CARDS, &power_overflow()).unwrap();
    let knight = s
        .battlefield()
        .iter()
        .copied()
        .find(|&slot| s.copiable(slot).name(&t) == names::WHITE_KNIGHT)
        .expect("White Knight on the battlefield");
    let object = s.current(s.object_ref(knight)).unwrap();
    let _ = s
        .add_counters(object, CounterKind::PlusOne, 125, true)
        .unwrap();
    s.set_profile(Profile::SMART);
    let Step::Decide(d) = next(&mut s, &t, &mut Scratch::new(), &mut Replay) else {
        panic!("the game ended");
    };
    assert_eq!((d.player, d.kind), (P0, DecisionKind::Priority));
    assert_eq!(s.derived(knight).power, 127);

    let budget = Budget {
        iterations: 60,
        trees: 1,
        parallel: false,
    };
    let mut agent = Mcts::new(&t, Sight::Omniscient, budget, 3);
    let mut x = Scratch::new();
    let obs = observe(&s, &t, &mut x, P0);
    let c = agent.choose(obs, &d, AgentDecision(0));
    assert!(
        matches!(d.candidates.option(c), Some(Opt::Cast { slot, .. })
        if s.copiable(slot).name(&t) == names::HOLY_STRENGTH)
    );
}

#[test]
fn kalonian_hydra_with_doubling_season_grows_through_six_attacks() {
    use vellum_engine::{Choice, apply};

    const BATTLEFIELD: &[Permanent] = &[
        Permanent::new(names::DOUBLING_SEASON),
        Permanent::new(names::KALONIAN_HYDRA).counters(CounterKind::PlusOne, 8),
    ];
    let scenario = Scenario::new("Kalonian Hydra attacks six times with Doubling Season")
        .seed(71)
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, BATTLEFIELD)
        .library(P0, PLAINS_20)
        .library(P1, PLAINS_20)
        .life(P1, 20_000);
    let (t, small) = position(&CARDS, &scenario).unwrap();
    let mut s = small.widen();
    let hydra = s
        .battlefield()
        .iter()
        .copied()
        .find(|&slot| s.copiable(slot).name(&t) == names::KALONIAN_HYDRA)
        .unwrap();
    let mut scratch = Scratch::new();
    let mut next_count = 8;
    let mut attacks_started = 0;
    let mut attacks_finished = 0;
    for _ in 0..1000 {
        let Step::Decide(d) = next(&mut s, &t, &mut scratch, &mut Replay) else {
            panic!(
                "game ended after {attacks_finished} attacks: {:?}",
                s.outcome()
            );
        };
        if attacks_started > attacks_finished
            && s.counters_of(hydra, CounterKind::PlusOne) != next_count
        {
            next_count *= 3;
            assert_eq!(s.counters_of(hydra, CounterKind::PlusOne), next_count);
            attacks_finished += 1;
            if attacks_finished == 6 {
                assert_eq!(next_count, 5832);
                return;
            }
        }
        let wanted = match d.kind {
            DecisionKind::Attacker if d.player == P0 && attacks_started == attacks_finished => {
                Opt::attack(hydra)
            }
            DecisionKind::Attacker | DecisionKind::Blocker => Opt::Done,
            DecisionKind::Priority => Opt::Pass,
            _ => panic!("unexpected decision {:?}", d.kind),
        };
        let choice = (0..u16::try_from(d.len()).unwrap())
            .map(Choice)
            .find(|&c| d.candidates.option(c) == Some(wanted))
            .unwrap_or_else(|| panic!("missing {wanted:?} at {:?}", d.kind));
        if wanted == Opt::attack(hydra) {
            attacks_started += 1;
        }
        apply(&mut s, &t, &mut scratch, &mut Replay, choice);
    }
    panic!("six attacks did not resolve");
}

const HYDRA_BATTLEFIELD: &[Permanent] = &[
    Permanent::new(names::KALONIAN_HYDRA),
    Permanent::new(PLAINS),
];

/// The Hydra's next attack doubles its 64 counters to 128, beyond `Small`'s power width.
/// Holy Strength raises its power to 129, enough to win this turn; without it P0 loses on
/// the next draw. Search must score the attack in `Large` to choose the winning spell.
#[test]
fn mcts_scores_a_hydra_attack_that_outgrows_small() {
    let scenario = Scenario::new("Hydra attacks past Small power")
        .at(5, P0, TurnStep::PrecombatMain)
        .permanents(P0, HYDRA_BATTLEFIELD)
        .hand(P0, &[names::HOLY_STRENGTH])
        .library(P0, &[])
        .life(P1, 129)
        .library(P1, PLAINS_20);
    let (t, mut s) = position(&CARDS, &scenario).unwrap();
    let hydra = s
        .battlefield()
        .iter()
        .copied()
        .find(|&slot| s.copiable(slot).name(&t) == names::KALONIAN_HYDRA)
        .unwrap();
    let object = s.current(s.object_ref(hydra)).unwrap();
    s.add_counters(object, CounterKind::PlusOne, 64, true)
        .unwrap();
    s.set_profile(Profile::SMART);
    let Step::Decide(d) = next(&mut s, &t, &mut Scratch::new(), &mut Replay) else {
        panic!("the game ended");
    };
    assert!(d.len() > 1, "search needs a choice to score");
    let mut agent = Mcts::new(
        &t,
        Sight::Omniscient,
        Budget {
            iterations: 60,
            trees: 1,
            parallel: false,
        },
        3,
    );
    let mut x = Scratch::new();
    let obs = observe(&s, &t, &mut x, P0);
    let choice = agent.choose(obs, &d, AgentDecision(0));
    assert!(
        matches!(d.candidates.option(choice), Some(Opt::Cast { slot, .. })
            if s.copiable(slot).name(&t) == names::HOLY_STRENGTH)
    );
}

/// Playing a land creates enough Scute Swarm copies to outgrow the small layout. A search
/// must still produce a value for that play by replaying its rollout in the large layout.
#[test]
fn mcts_values_landfall_that_outgrows_small() {
    const fn battlefield() -> [&'static str; 51] {
        let mut cards = [names::SCUTE_SWARM; 51];
        let mut i = 45;
        while i < 51 {
            cards[i] = names::FOREST;
            i += 1;
        }
        cards
    }
    const BOARD: &[&str] = &battlefield();
    let scenario = Scenario::new("Scute Swarm outgrows Small")
        .at(5, P0, TurnStep::PrecombatMain)
        .battlefield(P0, BOARD)
        .battlefield(P1, &[ISLAND; 59])
        .hand(P0, &[names::FOREST])
        .library(P0, &[ISLAND])
        .library(P1, &[ISLAND]);
    let (t, s, d) = arrange(&scenario);
    let land = (0..u16::try_from(d.len()).unwrap())
        .find(|&i| {
            matches!(
                d.candidates.option(vellum_engine::Choice(i)),
                Some(Opt::PlayLand(_))
            )
        })
        .expect("land play is offered");
    let mut wide = s.widen();
    let mut scratch = Scratch::new();
    let Step::Decide(wide_decision) = next(&mut wide, &t, &mut scratch, &mut Replay) else {
        panic!("the wide game ended before landfall");
    };
    let wide_land = (0..u16::try_from(wide_decision.len()).unwrap())
        .map(vellum_engine::Choice)
        .find(|&c| matches!(wide_decision.candidates.option(c), Some(Opt::PlayLand(_))))
        .expect("land play is offered in Large");
    vellum_engine::apply(&mut wide, &t, &mut scratch, &mut Replay, wide_land);
    for _ in 0..1000 {
        if wide.battlefield().len() > 128 {
            break;
        }
        let Step::Decide(decision) = next(&mut wide, &t, &mut scratch, &mut Replay) else {
            panic!("the wide game ended before landfall made 129 permanents");
        };
        if wide.battlefield().len() > 128 {
            break;
        }
        let pass = (0..u16::try_from(decision.len()).unwrap())
            .map(vellum_engine::Choice)
            .find(|&c| decision.candidates.option(c) == Some(Opt::Pass))
            .unwrap_or_else(|| {
                assert_eq!(
                    decision.kind,
                    DecisionKind::TriggerOrder,
                    "battlefield has {} permanents",
                    wide.battlefield().len()
                );
                vellum_engine::Choice(0)
            });
        vellum_engine::apply(&mut wide, &t, &mut scratch, &mut Replay, pass);
    }
    assert!(wide.battlefield().len() > 128);
    let mut agent = Mcts::new(
        &t,
        Sight::Omniscient,
        Budget {
            iterations: 4,
            trees: 1,
            parallel: false,
        },
        3,
    );
    let mut x = Scratch::new();
    agent.choose(observe(&s, &t, &mut x, P0), &d, AgentDecision(0));
    let search = agent.last_search().expect("a search ran");
    assert!(
        search.means[usize::from(land)].is_some(),
        "landfall has a value"
    );
}

/// P0's permanents for the identical triggers: Ocelot Pride, which has the city's blessing
/// with ten permanents, Staff of the Storyteller, Guide of Souls, and the Mask with two
/// Islands.
const TRIGGERS_BATTLEFIELD: &[Permanent] = &[
    Permanent::new(names::OCELOT_PRIDE),
    Permanent::new(names::STAFF_OF_THE_STORYTELLER),
    Permanent::new(names::GUIDE_OF_SOULS),
    Permanent::new(names::ILLUSIONARY_MASK),
    Permanent::new(ISLAND),
    Permanent::new(ISLAND),
    Permanent::new(PLAINS),
    Permanent::new(PLAINS),
    Permanent::new(PLAINS),
    Permanent::new(PLAINS),
];
const ISLANDS_5: &[&str] = &[ISLAND; 5];

/// On P0's turn 5, Ocelot Pride and Guide of Souls attack and gain life. At the end step
/// Ocelot Pride makes a Cat and a copy of it, two creature tokens made one at a time, so Staff
/// of the Storyteller and Guide of Souls each trigger twice. On turn 7 the Mask is activated
/// for X = 1, and only `Large` can record mana spent on X.
const fn identical_triggers() -> Scenario {
    Scenario::new("Two Staff triggers, then the Mask")
        .at(5, P0, TurnStep::PrecombatMain)
        .permanents(P0, TRIGGERS_BATTLEFIELD)
        .hand(P0, &[names::DANDAN])
        .library(P0, ISLANDS_5)
        .library(P1, PLAINS_20)
}

/// The choices of the line: pass, attack with Ocelot Pride and Guide of Souls, pass; at the
/// end step put a Staff trigger on the stack first, twice (`Small` asks again for the second
/// Staff trigger, which `Large` keeps in one batch with the first); P1 plays a land; pass; on
/// turn 7 activate the Mask and choose X = 1, the call that runs out of `Small`'s room.
const LINE: [Choice; 10] = [
    Choice::Index(0),
    Choice::Index(1),
    Choice::Index(1),
    Choice::Index(0),
    Choice::Index(1),
    Choice::Index(1),
    Choice::Index(1),
    Choice::Index(0),
    Choice::Index(3),
    Choice::Index(1),
];

/// A search plays a line again from its start when the line runs out of `Small`'s room. The
/// game played again in `Large` from the start does not reach the point where `Small` ran
/// out: `Large` keeps the two identical Staff triggers as one batch, so it asks one question
/// fewer at the end step and every later choice answers the wrong question. A champion game
/// crashed this way, applying a choice made at a trigger order to a decision about objects.
/// The search plays the line again in `Small` and goes on in `Large` from the state before the
/// call that ran out, as the game itself would have.
#[test]
fn a_line_through_identical_triggers_is_played_again_in_small_until_it_runs_out() {
    let (t, start, root) = arrange(&identical_triggers());
    let expected = widened_where_it_runs_out(&t, &start);

    // Played in `Large` from the start, the same choices answer other questions.
    let mut large = start.widen();
    let mut xl = Scratch::new();
    let mut follows = true;
    for (i, &c) in LINE.iter().enumerate() {
        if i > 0 {
            match next(&mut large, &t, &mut xl, &mut Replay) {
                Step::Decide(d) if d.accepts(c) => {}
                _ => {
                    follows = false;
                    break;
                }
            }
        }
        apply(&mut large, &t, &mut xl, &mut Replay, c);
    }
    assert!(
        !follows || large.first_difference(&expected).is_some(),
        "Large asks the same questions as Small, so this game no longer tests the replay"
    );

    let replayed = vellum_search::replayed(&t, start, &root, &LINE);
    assert_eq!(replayed.first_difference(&expected), None);
}

/// [`LINE`] played in `Small` from `start`, and in `Large` from the state before its call that
/// ran out of `Small`'s room: the game as a session would have widened it.
fn widened_where_it_runs_out(t: &GameTable, start: &State) -> State<Large> {
    // The line in `Small`, and in `Large` from the state before its call that ran out.
    let mut small = *start;
    let mut x = Scratch::new();
    let mut expected = None;
    for (i, &c) in LINE.iter().enumerate() {
        if i > 0 {
            let Step::Decide(d) = next(&mut small, t, &mut x, &mut Replay) else {
                panic!("the line ended at choice {i}");
            };
            assert!(d.accepts(c), "choice {i}: {c:?} for {d:?}");
        }
        let before = small;
        apply(&mut small, t, &mut x, &mut Replay, c);
        if small.outcome() == Some(Outcome::Stalled(StallReason::Capacity)) {
            assert_eq!(i, LINE.len() - 1, "the line ran out of Small's room early");
            let mut large = before.widen();
            apply(&mut large, t, &mut Scratch::new(), &mut Replay, c);
            expected = Some(large);
        }
    }
    expected.expect("the Mask's X runs out of Small's room")
}

/// The turn search scores a line through the identical Staff triggers and the Mask as the game
/// goes on in `Large` from the state before the call that ran out, as a tree's iteration is
/// played again. Its choices replayed in `Large` from the start would answer other questions,
/// as `a_line_through_identical_triggers_is_played_again_in_small_until_it_runs_out` shows,
/// and a champion game crashed that way. The turn search's turn here ends after P0's turn 7,
/// so the Mask is activated during the turn and not in the scoring rollout.
#[test]
fn a_turn_search_line_through_identical_triggers_is_played_again_in_small() {
    let (t, start, root) = arrange(&identical_triggers());
    let expected = widened_where_it_runs_out(&t, &start);
    let (replayed, score) = vellum_search::turn_replayed(&t, &start, &root, &LINE, 2);
    // The turn search plays below its root under its own profile (smart stops, search's
    // budgets, identical triggers and a quiet main phase passed), not the game's, so the
    // profile is not part of what this compares.
    let mut expected = expected;
    expected.set_profile(replayed.profile());
    assert_eq!(replayed.first_difference(&expected), None);
    assert!(score.is_some(), "the line has a score");
}
