//! The greedy agent and the rollout policy behind it (architecture §19.1, decision D21), in
//! a test pairing.

use crate::common::{fingerprint, pairing, play, table_of};
use vellum_cards::{CARDS, names};
use vellum_engine::card::{ObjectAbility, Purpose};
use vellum_engine::{
    Answers, Choice, Decision, DecisionKind, Format, GameTable, Observation, Opt, Outcome, Profile,
    Replay, Scratch, Seat, Small, State, Step, TurnStep, Zone, apply, next, observe,
};
use vellum_scenario::{Action, Live, P0, P1, Permanent, Scenario};
use vellum_search::{
    Agent, AgentDecision, Budget, GreedyAgent, Inline, RandomAgent, RolloutPolicy, find_agent,
};

#[test]
fn greedy_variant_names_use_canonical_rule_order() {
    for name in [
        "greedy",
        "greedy+hold",
        "greedy+waste",
        "greedy+combat",
        "greedy+hold+waste",
        "greedy+hold+combat",
        "greedy+waste+combat",
        "greedy+hold+waste+combat",
        "greedy+combat+walker",
        "greedy+hold+combat+walker",
        "greedy+waste+combat+walker",
        "greedy+hold+waste+combat+walker",
    ] {
        assert_eq!(find_agent(name).unwrap().unwrap().name, name);
    }
    for name in [
        "greedy+unknown",
        "greedy+combat+hold",
        "greedy+hold+hold",
        "greedy+walker",
        "greedy+walker+combat",
    ] {
        assert!(
            find_agent(name)
                .unwrap_err()
                .contains("hold, waste, combat")
        );
    }
}

#[test]
fn registered_greedy_matches_the_original_rollout_policy() {
    let t = pairing(0);
    let info = find_agent("greedy").unwrap().unwrap();
    for seed in 0..3 {
        let mut agent = (info.new)(&t, seed, Budget::DEFAULT);
        let policy = RolloutPolicy::new(&t);
        let mut s = State::<Small>::new(&t, seed, Profile::SMART).unwrap();
        let mut x = Scratch::new();
        let mut asked = [AgentDecision(0); 2];
        while let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) {
            let obs = observe(&s, &t, &mut x, d.decider);
            let c = agent.choose(obs, &d, asked[d.decider.index()].take());
            assert_eq!(c, policy.choose(&t, obs, &d));
            apply(&mut s, &t, &mut x, &mut Replay, c);
        }
    }
}

#[test]
fn seeded_games_with_the_combat_policy_repeat() {
    let t = pairing(0);
    let info = find_agent("greedy+hold+waste+combat").unwrap().unwrap();
    let run = || {
        let mut agents = [11, 22].map(|seed| (info.new)(&t, seed, Budget::DEFAULT));
        let mut s = State::<Small>::new(&t, 9, Profile::SMART).unwrap();
        let mut combat_decisions = 0;
        let outcome = play(&t, &mut s, &mut Scratch::new(), &mut agents, |_, d| {
            if matches!(d.kind, DecisionKind::Attacker | DecisionKind::Blocker) {
                combat_decisions += 1;
            }
        });
        assert!(combat_decisions > 0);
        (outcome, fingerprint(&s))
    };
    assert_eq!(run(), run());
}

/// Greedy against random, seats alternated: at least 90%. The CLI's 200-game tournament
/// measures the gate; this pins a smaller seeded sample so a weakened policy fails here.
#[test]
fn greedy_beats_random() {
    let t = table_of(["legacy-deadguy-ale"; 2]);
    let mut wins = 0;
    let games = 40;
    for seed in 0..games {
        let greedy = if seed % 2 == 0 { Seat::P0 } else { Seat::P1 };
        let mut agents: [Box<dyn Agent>; 2] = [
            Box::new(GreedyAgent::new(&t)),
            Box::new(RandomAgent::new(seed)),
        ];
        if greedy == Seat::P1 {
            agents.swap(0, 1);
        }
        let mut s = State::new(&t, seed, Profile::SMART).unwrap();
        let outcome = play(&t, &mut s, &mut Scratch::new(), &mut agents, |_, _| {});
        if outcome == Outcome::Win(greedy) {
            wins += 1;
        }
        assert!(
            !matches!(outcome, Outcome::Stalled(_)),
            "seed {seed}: {outcome:?}"
        );
    }
    assert!(wins * 10 >= games * 9, "greedy won {wins} of {games}");
}

/// The inline answers, recorded in the order they were given.
struct Recording<'a> {
    inline: Inline<'a>,
    answers: Vec<Choice>,
}

impl Answers for Recording<'_> {
    fn inline(&self) -> bool {
        true
    }

    fn answer(&mut self, obs: Observation<'_>, d: &Decision) -> Option<Choice> {
        let c = self.inline.answer(obs, d);
        self.answers.extend(c);
        c
    }
}

/// A rollout answers mid-resolution questions inline, running each body once on the
/// committed state; replaying the same answers through pauses must reach the same game
/// (§7.3, §17.4).
#[test]
fn inline_answers_replay_to_the_same_game() {
    let t = pairing(0);
    let policy = RolloutPolicy::new(&t);
    let mut inlined = 0;
    for seed in 0..8 {
        let mut s = State::new(&t, seed, Profile::SMART).unwrap();
        let mut x = Scratch::new();
        let mut asked = 0;
        let mut rec = Recording {
            inline: Inline {
                policy: &policy,
                t: &t,
            },
            answers: Vec::new(),
        };
        let outcome = loop {
            match next(&mut s, &t, &mut x, &mut rec) {
                Step::Over(outcome) => break outcome,
                Step::Decide(d) => {
                    asked += 1;
                    let c = policy.choose(&t, Observation::new(&s, d.decider), &d);
                    rec.answers.push(c);
                    apply(&mut s, &t, &mut x, &mut rec, c);
                }
            }
        };
        let (final_hash, answers) = (fingerprint(&s), rec.answers);
        inlined += answers.len() - asked;

        let mut r = State::new(&t, seed, Profile::SMART).unwrap();
        let mut x = Scratch::new();
        let mut answers = answers.into_iter();
        let replayed = loop {
            match next(&mut r, &t, &mut x, &mut Replay) {
                Step::Over(outcome) => break outcome,
                Step::Decide(_) => {
                    let c = answers.next().expect("as many answers as decisions");
                    apply(&mut r, &t, &mut x, &mut Replay, c);
                }
            }
        };
        assert_eq!(answers.next(), None, "seed {seed}: answers left over");
        assert_eq!(replayed, outcome, "seed {seed}");
        assert_eq!(fingerprint(&r), final_hash, "seed {seed}");
    }
    // Bodies really asked questions inline: the test has something to compare.
    assert!(inlined > 8, "{inlined} inline answers");
}

/// Aang's Iceberg's waterbend scries 2 over a Plains and Jace, the Mind Sculptor, with six
/// lands out: the inline answers send the Plains to the bottom and keep Jace on top, ahead of
/// the Island under them.
#[test]
fn a_rollout_scry_keeps_the_card_worth_drawing() {
    use names::{AANGS_ICEBERG, ISLAND, JACE_THE_MIND_SCULPTOR, PLAINS};
    let deck = [
        (1, AANGS_ICEBERG),
        (4, PLAINS),
        (4, ISLAND),
        (1, JACE_THE_MIND_SCULPTOR),
    ];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [&deck, &[(1, PLAINS)]]).unwrap();
    let mut s = State::new(&t, 0, Profile::SMART).unwrap();
    s.board().begin_at(3, Seat::P0, TurnStep::PrecombatMain);
    let named = |s: &State, name: &str| {
        s.library(Seat::P0)
            .iter()
            .copied()
            .find(|&slot| s.definition_name(&t, slot) == name)
            .unwrap()
    };
    let iceberg = named(&s, AANGS_ICEBERG);
    s.board().place(iceberg, Zone::Battlefield).unwrap();
    for name in [PLAINS, PLAINS, PLAINS, ISLAND, ISLAND, ISLAND] {
        let slot = named(&s, name);
        s.board().place(slot, Zone::Battlefield).unwrap();
    }
    let top_first = [
        named(&s, PLAINS),
        named(&s, JACE_THE_MIND_SCULPTOR),
        named(&s, ISLAND),
    ];
    s.board().order_library(Seat::P0, &top_first);

    let policy = RolloutPolicy::new(&t);
    let mut x = Scratch::new();
    let mut inline = Inline {
        policy: &policy,
        t: &t,
    };
    let waterbend = Opt::Activate {
        slot: iceberg,
        ability: ObjectAbility::own(1),
    };
    let mut activated = false;
    while s.object(iceberg).zone() != Zone::Graveyard {
        let Step::Decide(d) = next(&mut s, &t, &mut x, &mut inline) else {
            panic!("the game ended");
        };
        let offered = d
            .candidates
            .options()
            .position(|option| option == waterbend);
        let c = match offered {
            Some(i) if !activated && d.kind == DecisionKind::Priority => {
                activated = true;
                Choice(i as u16)
            }
            _ => policy.choose(&t, Observation::new(&s, d.decider), &d),
        };
        apply(&mut s, &t, &mut x, &mut inline, c);
    }
    let top_first: Vec<&str> = s
        .library(Seat::P0)
        .iter()
        .rev()
        .map(|&slot| s.definition_name(&t, slot))
        .collect();
    assert_eq!(top_first, [JACE_THE_MIND_SCULPTOR, ISLAND, PLAINS]);
}

/// The policy's answer at the decision `scenario`'s actions lead to, which must be for
/// `purpose`: the card it picks, by name, or else the option.
fn answer_for(scenario: &Scenario, purpose: Purpose) -> (Option<&'static str>, Option<Opt>) {
    let mut live = Live::new(&CARDS, scenario).unwrap();
    for &action in scenario.actions {
        live.act(action).unwrap();
    }
    let Step::Decide(d) = live.position(Action::pass(P0)).unwrap() else {
        panic!("the game ended");
    };
    assert_eq!(d.prompt.purpose, purpose, "{d:?}");
    let policy = RolloutPolicy::new(live.table());
    let c = policy.choose(live.table(), Observation::new(live.state(), d.decider), &d);
    (live.name_of(&d, c), d.candidates.option(c))
}

/// A crew cost is paid with the creature least worth keeping untapped, where any other
/// choice of a permanent takes the one worth most: of a Snapcaster Mage, a Trinket Mage and
/// an Elite Spellbinder, the policy values the Trinket Mage least and the Spellbinder most.
#[test]
fn a_crew_cost_taps_the_least_valuable_creature() {
    use names::{
        ELITE_SPELLBINDER, JACE_VRYNS_PRODIGY, PLAINS, SNAPCASTER_MAGE, SWIFT_RECONFIGURATION,
        TRINKET_MAGE,
    };
    const CREW: Scenario = Scenario::new("crew")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(JACE_VRYNS_PRODIGY),
                Permanent::new(SNAPCASTER_MAGE),
                Permanent::new(TRINKET_MAGE),
                Permanent::new(ELITE_SPELLBINDER),
                Permanent::new(PLAINS),
            ],
        )
        .hand(P0, &[SWIFT_RECONFIGURATION])
        .library(P0, &[PLAINS; 4])
        .library(P1, &[PLAINS; 4])
        .actions(&[
            Action::cast(P0, SWIFT_RECONFIGURATION),
            Action::choose(P0, DecisionKind::Target, JACE_VRYNS_PRODIGY),
            Action::Resolve,
            Action::activate_granted(P0, JACE_VRYNS_PRODIGY, 0),
        ]);
    let (card, _) = answer_for(&CREW, Purpose::Crew);
    assert_eq!(card, Some(TRINKET_MAGE));
}

/// The life a land asks so as to enter untapped is paid only from above 10 life, where any
/// other "may" is taken.
#[test]
fn life_for_an_untapped_land_is_paid_only_from_above_ten() {
    const SPRINGS: Scenario = Scenario::new("pay life")
        .hand(P0, &[names::SINK_INTO_STUPOR])
        .library(P1, &[names::PLAINS])
        .actions(&[Action::PlayLand {
            player: P0,
            card: names::SINK_INTO_STUPOR,
        }]);
    let pays = |life| answer_for(&SPRINGS.life(P0, life), Purpose::PayLife).1;
    assert_eq!(pays(11), Some(Opt::Yes));
    assert_eq!(pays(10), Some(Opt::No));
}

/// A process that may be repeated, as Ad Nauseam's, which costs life with each pass, goes on
/// only from above 10 life: a seat stops at ten. The question is the land's above, asked with
/// the purpose of a repeat.
#[test]
fn a_process_that_may_be_repeated_goes_on_only_from_above_ten_life() {
    use vellum_engine::card::Prompt;
    const SPRINGS: Scenario = Scenario::new("repeat")
        .hand(P0, &[names::SINK_INTO_STUPOR])
        .library(P1, &[names::PLAINS])
        .actions(&[Action::PlayLand {
            player: P0,
            card: names::SINK_INTO_STUPOR,
        }]);
    let repeats = |life| {
        let mut live = Live::new(&CARDS, &SPRINGS.life(P0, life)).unwrap();
        for &action in SPRINGS.actions {
            live.act(action).unwrap();
        }
        let Step::Decide(d) = live.position(Action::pass(P0)).unwrap() else {
            panic!("the game ended");
        };
        let d = Decision {
            prompt: Prompt::new(Purpose::Repeat),
            ..d
        };
        let policy = RolloutPolicy::new(live.table());
        let c = policy.choose(live.table(), Observation::new(live.state(), d.decider), &d);
        d.candidates.option(c)
    };
    assert_eq!(repeats(11), Some(Opt::Yes));
    assert_eq!(repeats(10), Some(Opt::No));
}

/// Life asked so that an effect does not happen, as cumulative upkeep asks it, is paid only
/// while more than 5 life would be left: a seat stops paying at five life. The question is the
/// land's above, asked with the purpose and amount of an "unless".
#[test]
fn life_for_an_unless_is_paid_only_while_more_than_five_would_be_left() {
    use vellum_engine::card::Prompt;
    const SPRINGS: Scenario = Scenario::new("pay life")
        .hand(P0, &[names::SINK_INTO_STUPOR])
        .library(P1, &[names::PLAINS])
        .actions(&[Action::PlayLand {
            player: P0,
            card: names::SINK_INTO_STUPOR,
        }]);
    let pays = |life, cost| {
        let mut live = Live::new(&CARDS, &SPRINGS.life(P0, life)).unwrap();
        for &action in SPRINGS.actions {
            live.act(action).unwrap();
        }
        let Step::Decide(d) = live.position(Action::pass(P0)).unwrap() else {
            panic!("the game ended");
        };
        let d = Decision {
            prompt: Prompt::new(Purpose::UnlessPaysLife).count(cost),
            ..d
        };
        let policy = RolloutPolicy::new(live.table());
        let c = policy.choose(live.table(), Observation::new(live.state(), d.decider), &d);
        d.candidates.option(c)
    };
    assert_eq!(pays(10, 4), Some(Opt::Yes));
    assert_eq!(pays(9, 4), Some(Opt::No));
    assert_eq!(pays(7, 2), Some(Opt::No));
}

/// A rollout has a creature fight only when it is not the one creature that dies: Balduvian
/// Bears, a 2/2, takes a fight with Wind Drake, a 2/2 that dies too, but not one with Giant
/// Spider, a 2/4 that survives it. The question is the land's above, asked with the purpose of
/// a "you may have [it] fight [that creature]" about the two creatures.
#[test]
fn a_rollout_fights_unless_only_its_creature_dies() {
    use vellum_engine::card::Prompt;
    const BEARS: Scenario = Scenario::new("fight")
        .battlefield(P0, &[names::BALDUVIAN_BEARS])
        .hand(P0, &[names::SINK_INTO_STUPOR])
        .library(P1, &[names::PLAINS])
        .actions(&[Action::PlayLand {
            player: P0,
            card: names::SINK_INTO_STUPOR,
        }]);
    const DRAKE: Scenario = BEARS.battlefield(P1, &[names::WIND_DRAKE]);
    const SPIDER: Scenario = BEARS.battlefield(P1, &[names::GIANT_SPIDER]);
    let fights = |scenario: &Scenario| {
        let mut live = Live::new(&CARDS, scenario).unwrap();
        for &action in scenario.actions {
            live.act(action).unwrap();
        }
        let Step::Decide(d) = live.position(Action::pass(P0)).unwrap() else {
            panic!("the game ended");
        };
        let obs = Observation::new(live.state(), d.decider);
        let about = obs
            .battlefield()
            .iter()
            .copied()
            .filter(|&slot| live.name(slot) != names::SINK_INTO_STUPOR)
            .collect();
        let d = Decision {
            prompt: Prompt::new(Purpose::Fight),
            about,
            ..d
        };
        let policy = RolloutPolicy::new(live.table());
        let c = policy.choose(live.table(), obs, &d);
        d.candidates.option(c)
    };
    assert_eq!(fights(&DRAKE), Some(Opt::Yes));
    assert_eq!(fights(&SPIDER), Some(Opt::No));
}
