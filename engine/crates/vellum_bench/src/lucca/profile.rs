//! The champion benchmark's ungated subjects for `callgrind_annotate`, in the `profile` group
//! of `lucca_counts`: the parts a decision's search is made of, measured apart from it.
//!
//! - [`roll`]: the champion's softmax rollouts ([`soft_rollout`] at [`ROLLOUT_TEMPERATURE`])
//!   from each reached decision, [`ROLLOUTS`] apiece, each from a copy with its own seed;
//! - [`replay`]: the engine alone, `next` plus `apply`, replaying the answers recorded from
//!   the same kind of rollouts, so the policy costs nothing;
//! - [`decide`]: the rollout policy alone, choosing by softmax on decisions sampled from those
//!   rollouts every [`SAMPLE_EVERY`].
//!
//! A reached decision is in [`Small`] or, where its game outgrew `Small`, in [`Large`]; each
//! subject plays both layouts' parts.

use vellum_engine::card::Ability;
use vellum_engine::rng::SplitMix64;
use vellum_engine::{
    Answers, Choice, Decision, GameTable, Large, Layout, Observation, Outcome, Scratch, Small,
    State, Step, apply_decided, next,
};
use vellum_search::{Inline, ROLLOUT_TEMPERATURE, RolloutPolicy, Softmax, soft_rollout};

use super::{Reach, Workload};

/// Rollouts per reached decision.
pub const ROLLOUTS: u64 = 4;

/// Every how many decisions of a recorded rollout the policy subject samples one.
pub const SAMPLE_EVERY: u64 = 16;

/// The seed the policy subject's softmax draws from.
const POLICY_SEED: u64 = 0x00C0_FFEE;

/// A rollout's start: the reached state, the table it is played on and its softmax seed.
pub struct Start<L: Layout> {
    pub table: usize,
    pub state: State<L>,
    pub seed: u64,
}

/// A rollout's answers, the decisions' and the inline questions' alike, in the order the
/// engine asked them, for [`replay`].
pub struct Script<L: Layout> {
    pub table: usize,
    pub start: State<L>,
    pub answers: Vec<Choice>,
}

/// One layout's starts, scripts and sampled decisions.
pub struct Part<L: Layout> {
    pub starts: Vec<Start<L>>,
    pub scripts: Vec<Script<L>>,
    pub samples: Vec<(usize, State<L>, Decision<L>)>,
}

impl<L: Layout> Default for Part<L> {
    fn default() -> Self {
        Part {
            starts: Vec::new(),
            scripts: Vec::new(),
            samples: Vec::new(),
        }
    }
}

/// Everything the profile subjects measure, built before measuring.
pub struct Profile {
    pub tables: Vec<GameTable>,
    pub policies: Vec<RolloutPolicy>,
    pub small: Part<Small>,
    pub large: Part<Large>,
    /// Decisions `next` returned in the recorded rollouts.
    pub decisions: u64,
}

/// The working memory the subjects play on, allocated once so a measurement allocates nothing
/// of its own.
pub struct Memory {
    small: (Scratch<Small>, Box<State<Small>>),
    large: Option<(Scratch<Large>, Box<State<Large>>)>,
}

impl Profile {
    /// The rollouts' starts from every reached decision of `workloads`, and their recorded
    /// answers and sampled decisions.
    pub fn new(workloads: Vec<Workload>) -> Profile {
        let mut p = Profile {
            tables: Vec::new(),
            policies: Vec::new(),
            small: Part::default(),
            large: Part::default(),
            decisions: 0,
        };
        for w in workloads {
            let table = p.tables.len();
            let policy = RolloutPolicy::new(&w.set.table);
            for (k, (position, reached)) in w.set.file.positions.iter().zip(w.reached).enumerate() {
                for r in 0..ROLLOUTS {
                    let seed = position.seed ^ ((k as u64) << 8 | r);
                    match &reached {
                        Reach::Small(x) => p.small.starts.push(Start {
                            table,
                            state: x.state,
                            seed,
                        }),
                        Reach::Large(x) => p.large.starts.push(Start {
                            table,
                            state: x.state.clone(),
                            seed,
                        }),
                    }
                }
            }
            p.tables.push(w.set.table);
            p.policies.push(policy);
        }
        p.decisions = record(&p.tables, &p.policies, &mut p.small)
            + record(&p.tables, &p.policies, &mut p.large);
        p
    }

    /// The rollouts in all.
    pub fn rollouts(&self) -> u64 {
        (self.small.starts.len() + self.large.starts.len()) as u64
    }

    /// The decisions the policy subject samples.
    pub fn samples(&self) -> u64 {
        (self.small.samples.len() + self.large.samples.len()) as u64
    }

    pub fn memory(&self) -> Memory {
        let small = self.small.starts[0].state;
        Memory {
            small: (Scratch::unchecked(), Box::new(small)),
            large: self
                .large
                .starts
                .first()
                .map(|s| (Scratch::unchecked(), Box::new(s.state.clone()))),
        }
    }
}

/// The rollout policy inline, drawing by softmax and recording its answers.
struct Recording<'a, 'r> {
    policy: &'a RolloutPolicy,
    t: &'a GameTable,
    soft: Softmax<'r>,
    answers: Vec<Choice>,
}

impl<L: Layout> Answers<L> for Recording<'_, '_> {
    fn inline(&self) -> bool {
        true
    }

    fn answer(&mut self, obs: Observation<'_, L>, d: &Decision<L>) -> Option<Choice> {
        let c = self.policy.choose_soft(self.t, obs, d, &mut self.soft);
        self.answers.push(c);
        Some(c)
    }

    fn answer_for_ability(
        &mut self,
        obs: Observation<'_, L>,
        d: &Decision<L>,
        ability: &'static Ability,
    ) -> Option<Choice> {
        let mut inline = Inline {
            policy: self.policy,
            t: self.t,
        };
        let c = inline.answer_for_ability(obs, d, ability);
        self.answers.extend(c);
        c
    }
}

/// Plays each start of `part` out by softmax, recording every answer into its script and
/// sampling decisions with the states they were asked in. The decisions `next` returned.
fn record<L: Layout>(tables: &[GameTable], policies: &[RolloutPolicy], part: &mut Part<L>) -> u64 {
    let mut x = Scratch::<L>::unchecked();
    let mut decisions = 0;
    for start in &part.starts {
        let (t, policy) = (&tables[start.table], &policies[start.table]);
        let mut s = start.state.clone();
        let mut rng = SplitMix64::new(start.seed);
        let mut a = Recording {
            policy,
            t,
            soft: Softmax {
                rng: &mut rng,
                temperature: ROLLOUT_TEMPERATURE,
            },
            answers: Vec::new(),
        };
        loop {
            match next(&mut s, t, &mut x, &mut a) {
                Step::Over(_) => break,
                Step::Decide(d) => {
                    if decisions % SAMPLE_EVERY == 0 {
                        part.samples.push((start.table, s.clone(), d.clone()));
                    }
                    decisions += 1;
                    let c = policy.choose_soft(t, Observation::new(&s, d.decider), &d, &mut a.soft);
                    a.answers.push(c);
                    apply_decided(&mut s, t, &mut x, &mut a, &d, c);
                }
            }
        }
        part.scripts.push(Script {
            table: start.table,
            start: start.state.clone(),
            answers: a.answers,
        });
    }
    decisions
}

/// Answers from a script, inline, in order.
struct Scripted<'a> {
    answers: std::slice::Iter<'a, Choice>,
}

impl<L: Layout> Answers<L> for Scripted<'_> {
    fn inline(&self) -> bool {
        true
    }

    fn answer(&mut self, _obs: Observation<'_, L>, _d: &Decision<L>) -> Option<Choice> {
        self.answers.next().copied()
    }

    fn answer_for_ability(
        &mut self,
        _obs: Observation<'_, L>,
        _d: &Decision<L>,
        _ability: &'static Ability,
    ) -> Option<Choice> {
        self.answers.next().copied()
    }
}

/// A number that depends on how a game ended, to fold into a subject's result.
fn score<L: Layout>(outcome: Outcome, s: &State<L>) -> u64 {
    let ended = match outcome {
        Outcome::Win(p) => p.index() as u64,
        Outcome::Draw => 2,
        Outcome::Stalled(_) => 3,
    };
    ended + u64::from(s.turn().number())
}

/// Every start rolled out by softmax from a copy, as the champion's search rolls out.
pub fn roll(p: &Profile, m: &mut Memory) -> u64 {
    let mut sum = roll_part(p, &p.small, &mut m.small.0, &mut m.small.1);
    if let Some((x, s)) = &mut m.large {
        sum += roll_part(p, &p.large, x, s);
    }
    sum
}

/// The starts reached in [`Small`] rolled out as [`roll`] does, and nothing of [`Large`]'s.
/// For the allocation test, which holds the `Small` rollout loop to no heap allocation.
pub fn roll_small(p: &Profile, m: &mut Memory) -> u64 {
    roll_part(p, &p.small, &mut m.small.0, &mut m.small.1)
}

fn roll_part<L: Layout>(p: &Profile, part: &Part<L>, x: &mut Scratch<L>, s: &mut State<L>) -> u64 {
    let mut sum = 0;
    for start in &part.starts {
        s.clone_from(&start.state);
        let mut rng = SplitMix64::new(start.seed);
        let mut soft = Softmax {
            rng: &mut rng,
            temperature: ROLLOUT_TEMPERATURE,
        };
        let t = &p.tables[start.table];
        let outcome = soft_rollout(s, t, x, &p.policies[start.table], &mut soft);
        sum += score(outcome, s);
    }
    sum
}

/// Every script replayed: the engine's `next` and `apply`, and nothing of the policy.
pub fn replay(p: &Profile, m: &mut Memory) -> u64 {
    let mut sum = replay_part(p, &p.small, &mut m.small.0, &mut m.small.1);
    if let Some((x, s)) = &mut m.large {
        sum += replay_part(p, &p.large, x, s);
    }
    sum
}

fn replay_part<L: Layout>(
    p: &Profile,
    part: &Part<L>,
    x: &mut Scratch<L>,
    s: &mut State<L>,
) -> u64 {
    let mut sum = 0;
    for script in &part.scripts {
        let t = &p.tables[script.table];
        s.clone_from(&script.start);
        let mut a = Scripted {
            answers: script.answers.iter(),
        };
        let outcome = loop {
            match next(s, t, x, &mut a) {
                Step::Over(outcome) => break outcome,
                Step::Decide(d) => {
                    let c = *a.answers.next().expect("a scripted answer");
                    apply_decided(s, t, x, &mut a, &d, c);
                }
            }
        };
        sum += score(outcome, s);
    }
    sum
}

/// The policy's softmax answer to each sampled decision.
pub fn decide(p: &Profile) -> u64 {
    let mut rng = SplitMix64::new(POLICY_SEED);
    let mut soft = Softmax {
        rng: &mut rng,
        temperature: ROLLOUT_TEMPERATURE,
    };
    decide_part(p, &p.small, &mut soft) + decide_part(p, &p.large, &mut soft)
}

fn decide_part<L: Layout>(p: &Profile, part: &Part<L>, soft: &mut Softmax<'_>) -> u64 {
    part.samples
        .iter()
        .map(|(table, s, d)| {
            let t = &p.tables[*table];
            let obs = Observation::new(s, d.decider);
            u64::from(p.policies[*table].choose_soft(t, obs, d, soft).index())
        })
        .sum()
}
