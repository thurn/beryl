//! What a decision's search did: the steps it spent in each phase ([`Phases`]), and the
//! first four decisions below a root choice, grouped by what each world showed.

use std::collections::BTreeMap;

use super::{
    Choice, Decision, DecisionKind, EVAL_STEPS, GameTable, ITERATION_STEPS, Layout, LongSearch,
    Observation, Seat, State, Tree, WORLD_STEPS,
};

/// The engine steps a long-think decision spent, by what it spent them on. The phases add up
/// to the decision's [`crate::Search::work`] ([`Phases::steps`]), except when a search is
/// stopped or held before a new tree's first iteration: the tree's world is counted here, but
/// a tree's work starts counting only at its first iteration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Phases {
    /// Engine steps in the rollouts that score the trees' leaves and the turn search's lines.
    pub rollout: u64,
    /// The other engine steps: walking the trees down to their leaves, or playing the turn
    /// search's lines to the end of the turn.
    pub tree: u64,
    /// Worlds dealt, each charged [`WORLD_STEPS`].
    pub worlds: u64,
    /// Positions evaluated instead of played out, each charged [`EVAL_STEPS`].
    pub evaluations: u64,
    /// Iterations of a tree or lines started by the turn search, each charged
    /// [`ITERATION_STEPS`] for its copy of the root.
    pub iterations: u64,
    /// Every step of the paired check of the search's choice against the default answer,
    /// its worlds and rollouts included ([`super::Options::paired`]).
    pub paired: u64,
}

impl Phases {
    /// The steps charged for dealing worlds.
    pub fn world_steps(self) -> u64 {
        self.worlds * WORLD_STEPS
    }

    /// The steps charged for evaluations.
    pub fn evaluation_steps(self) -> u64 {
        self.evaluations * EVAL_STEPS
    }

    /// The steps charged for the iterations' copies of the root.
    pub fn iteration_steps(self) -> u64 {
        self.iterations * ITERATION_STEPS
    }

    /// Every step the decision spent.
    pub fn steps(self) -> u64 {
        self.rollout
            + self.tree
            + self.world_steps()
            + self.evaluation_steps()
            + self.iteration_steps()
            + self.paired
    }

    /// What was spent since `before`, a reading of the same search.
    pub(super) fn since(self, before: Self) -> Self {
        Self {
            rollout: self.rollout - before.rollout,
            tree: self.tree - before.tree,
            worlds: self.worlds - before.worlds,
            evaluations: self.evaluations - before.evaluations,
            iterations: self.iterations - before.iterations,
            paired: self.paired - before.paired,
        }
    }

    pub(super) fn add(&mut self, other: Self) {
        self.rollout += other.rollout;
        self.tree += other.tree;
        self.worlds += other.worlds;
        self.evaluations += other.evaluations;
        self.iterations += other.iterations;
        self.paired += other.paired;
    }
}

/// The steps a tree or turn search charges beyond its scratch's engine counts (worlds,
/// evaluations and iterations), counted where it charges them, and how many of the engine's
/// steps were spent in rollouts.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Charges {
    steps: u64,
    worlds: u64,
    evaluations: u64,
    iterations: u64,
    rollout: u64,
}

impl Charges {
    /// The steps charged beyond the scratch's counts.
    pub(super) fn steps(&self) -> u64 {
        self.steps
    }

    pub(super) fn world(&mut self) {
        self.steps += WORLD_STEPS;
        self.worlds += 1;
    }

    pub(super) fn evaluation(&mut self) {
        self.steps += EVAL_STEPS;
        self.evaluations += 1;
    }

    pub(super) fn iteration(&mut self) {
        self.steps += ITERATION_STEPS;
        self.iterations += 1;
    }

    /// Records that `steps` of the engine's counted steps were a rollout's.
    pub(super) fn rollout(&mut self, steps: u64) {
        self.rollout += steps;
    }

    pub(super) fn add(&mut self, other: &Self) {
        self.steps += other.steps;
        self.worlds += other.worlds;
        self.evaluations += other.evaluations;
        self.iterations += other.iterations;
        self.rollout += other.rollout;
    }

    /// The phases of a search whose scratch counted `engine` steps, these charges' included.
    pub(super) fn phases(&self, engine: u64) -> Phases {
        Phases {
            rollout: self.rollout,
            tree: engine - self.rollout,
            worlds: self.worlds,
            evaluations: self.evaluations,
            iterations: self.iterations,
            paired: 0,
        }
    }
}

const LEVELS: usize = 4;

/// The ordinary search's choice and the observed branches for the two requested moves.
pub struct TreeReport {
    pub choice: Choice,
    pub branches: [Branch; 2],
    pub anchor: Option<super::AnchorCheck>,
    pub turn: Option<super::TurnReport>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Visits {
    pub count: u64,
    reward: f64,
}

impl Visits {
    /// The visit-weighted mean score for the player at the root.
    pub fn mean(self) -> Option<f64> {
        (self.count > 0).then(|| self.reward / self.count as f64)
    }

    fn add(&mut self, other: Self) {
        self.count += other.count;
        self.reward += other.reward;
    }
}

pub struct Branch {
    pub visits: Visits,
    /// Each successive level follows the most visited child of the preceding level.
    pub levels: Vec<Level>,
}

pub struct Level {
    /// A resampling tree can reach several different decisions below a move.
    pub decisions: Vec<ReachedDecision>,
    /// The most visited child as (decision index, child index).
    pub follow: Option<(usize, usize)>,
}

pub struct ReachedDecision {
    pub player: Seat,
    pub kind: DecisionKind,
    pub trees: usize,
    pub children: Vec<(String, Visits)>,
}

type Labels<L> = fn(&GameTable, &State<L>, &Decision<L>) -> Vec<String>;

pub(super) struct Capture<L: Layout> {
    choices: [Choice; 2],
    labels: Labels<L>,
    branches: [Branch; 2],
}

impl<L: Layout> LongSearch<L> {
    /// Chooses as usual, also reporting the top of the two requested branches.
    /// `labels` names candidates in the world where the search encountered them.
    /// Reports visits made by this call, so use a fresh agent for a whole-position report.
    pub fn choose_with_tree(
        &mut self,
        obs: Observation<'_, L>,
        d: &Decision<L>,
        choices: [Choice; 2],
        labels: Labels<L>,
    ) -> TreeReport {
        let mut capture = Capture {
            choices,
            labels,
            branches: choices.map(|_| Branch {
                visits: Visits::default(),
                levels: Vec::new(),
            }),
        };
        let choice = self.choose_traced(obs, d, self.decision, Some(&mut capture));
        TreeReport {
            choice,
            branches: capture.branches,
            anchor: self.last.as_ref().and_then(|search| search.anchor),
            turn: self.last.as_ref().and_then(|search| search.turn),
        }
    }
}

impl<L: Layout> Capture<L> {
    pub(super) fn finish_turn(&mut self, search: &crate::Search) {
        for (choice, branch) in self.choices.into_iter().zip(&mut self.branches) {
            let i = usize::from(choice.index());
            branch.visits = Visits {
                count: u64::from(search.visits[i]),
                reward: search.rewards[i],
            };
        }
    }

    pub(super) fn start(&self, trees: &mut [Tree<L>]) {
        for tree in trees {
            tree.trace = Some(Box::new(Trace {
                choices: self.choices,
                labels: self.labels,
                moves: vec![Move::default(), Move::default()],
                path: Vec::with_capacity(1 + LEVELS),
            }));
        }
    }

    pub(super) fn finish(&mut self, trees: &mut [Tree<L>]) {
        let traces: Vec<_> = trees
            .iter_mut()
            .filter_map(|tree| tree.trace.take())
            .collect();
        self.branches = self.choices.map(|choice| {
            let roots = traces
                .iter()
                .filter_map(|trace| Some((trace.moves.as_slice(), trace.root(choice)?)))
                .collect();
            branch(roots)
        });
    }
}

#[derive(Debug)]
pub(super) struct Trace<L: Layout> {
    choices: [Choice; 2],
    labels: Labels<L>,
    moves: Vec<Move>,
    path: Vec<usize>,
}

#[derive(Debug, Default)]
struct Move {
    visits: Visits,
    decisions: Vec<DecisionTrace>,
}

#[derive(Debug)]
struct DecisionTrace {
    player: Seat,
    kind: DecisionKind,
    children: BTreeMap<String, usize>,
}

impl<L: Layout> Trace<L> {
    fn root(&self, choice: Choice) -> Option<usize> {
        self.choices.iter().position(|&c| c == choice)
    }

    pub(super) fn enter(&mut self, choice: Choice) {
        self.path.clear();
        self.path.extend(self.root(choice));
    }

    pub(super) fn advance(
        &mut self,
        table: &GameTable,
        state: &State<L>,
        d: &Decision<L>,
        choice: Choice,
        policy_only: bool,
    ) {
        let Some(&parent) = self.path.last().filter(|_| self.path.len() <= LEVELS) else {
            return;
        };
        let mut next = self.moves.len();
        let decisions = &mut self.moves[parent].decisions;
        let i = decisions
            .iter()
            .position(|g| g.player == d.player && g.kind == d.kind);
        let group = i.unwrap_or_else(|| {
            decisions.push(DecisionTrace {
                player: d.player,
                kind: d.kind,
                children: BTreeMap::new(),
            });
            decisions.len() - 1
        });
        for (i, label) in (self.labels)(table, state, d).into_iter().enumerate() {
            let selected = i == usize::from(choice.index());
            if !policy_only || selected {
                let child = *decisions[group].children.entry(label).or_insert_with(|| {
                    let index = next;
                    next += 1;
                    index
                });
                if selected {
                    self.path.push(child);
                }
            }
        }
        self.moves.resize_with(next, Move::default);
    }

    pub(super) fn score(&mut self, reward: f64) {
        for &i in &self.path {
            self.moves[i].visits.add(Visits { count: 1, reward });
        }
    }
}

type NodeRef<'a> = (&'a [Move], usize);

struct Group<'a> {
    player: Seat,
    kind: DecisionKind,
    trees: usize,
    children: BTreeMap<&'a str, (Visits, Vec<NodeRef<'a>>)>,
}

fn branch(mut nodes: Vec<NodeRef<'_>>) -> Branch {
    let mut visits = Visits::default();
    for &(moves, i) in &nodes {
        visits.add(moves[i].visits);
    }
    let mut levels = Vec::new();
    while !nodes.is_empty() && levels.len() < LEVELS {
        let groups = groups(&nodes);
        if groups.is_empty() {
            break;
        }
        let mut best = 0;
        let mut follow = None;
        let mut next = Vec::new();
        let decisions = groups
            .into_iter()
            .enumerate()
            .map(|(g, group)| ReachedDecision {
                player: group.player,
                kind: group.kind,
                trees: group.trees,
                children: group
                    .children
                    .into_iter()
                    .enumerate()
                    .map(|(c, (label, (visits, nodes)))| {
                        if visits.count > best {
                            best = visits.count;
                            follow = Some((g, c));
                            next = nodes;
                        }
                        (label.to_owned(), visits)
                    })
                    .collect(),
            })
            .collect();
        levels.push(Level { decisions, follow });
        nodes = next;
    }
    Branch { visits, levels }
}

fn groups<'a>(nodes: &[NodeRef<'a>]) -> Vec<Group<'a>> {
    let mut groups: Vec<Group<'_>> = Vec::new();
    // Each tree contributes one node at most: it already grouped moves by decision and label.
    for &(moves, i) in nodes {
        for decision in &moves[i].decisions {
            let group = if let Some(group) = groups
                .iter_mut()
                .find(|g| g.player == decision.player && g.kind == decision.kind)
            {
                group
            } else {
                groups.push(Group {
                    player: decision.player,
                    kind: decision.kind,
                    trees: 0,
                    children: BTreeMap::new(),
                });
                groups.last_mut().unwrap()
            };
            group.trees += 1;
            for (label, &child) in &decision.children {
                let (visits, nodes) = group.children.entry(label).or_default();
                visits.add(moves[child].visits);
                nodes.push((moves, child));
            }
        }
    }
    groups
}
