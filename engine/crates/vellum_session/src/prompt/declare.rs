//! The declare shape: creatures each aimed at something, the attackers and what each attacks,
//! or the blockers and the attackers they block.
//!
//! [CR 508.1a](https://yawgatog.com/resources/magic-rules/#R5081a): "The active player
//! chooses which creatures that they control, if any, will attack."
//! [CR 508.1b](https://yawgatog.com/resources/magic-rules/#R5081b): "If the defending player
//! controls any planeswalkers, ... the active player announces which player, planeswalker, or
//! battle each of the chosen creatures is attacking."
//! [CR 509.1a](https://yawgatog.com/resources/magic-rules/#R5091a): "The defending player
//! chooses which creatures they control, if any, will block. ... For each of the chosen
//! creatures, the defending player chooses one creature for it to block".
//!
//! The engine takes a declaration one pick at a time: a creature, then what it is aimed at
//! where there is more than one thing, then the next, then an end (architecture §11). The
//! prompt holds the declaration in the making, changed at will until it is confirmed, and
//! its run makes the picks as the engine asks for them ([`Aims`]).

use std::collections::HashSet;

use vellum_engine::card::{Part, Purpose};
use vellum_engine::{Choice, Decision, Layout, Opt, SlotId as _, State};

use vellum_messages::Msg;

use super::ahead;
use super::held::{Clicked, Run, Step, Table, Want, alike, labelled, named, options};
use super::{ButtonId, Click, Marked, ObjectId, Pair, PartName, PromptView, ShapeBody};
use crate::prompt::wording::counted;
use crate::protocol::{Candidate, DecisionView, Side};
use crate::script::{Arrow, Mark, Subject};

/// The state of a declaration.
#[derive(Clone, Debug)]
pub(crate) struct Declare {
    purpose: Purpose,
    arrow: Arrow,
    /// Whether a line is drawn from each creature declared to what it is aimed at: a
    /// blocker's to its attacker, and an attacker's to a planeswalker. The stage draws no
    /// line to a player (Arena, `IEXcjBn3BXk 22:16.53`), as the script draws none
    /// (`script/spans.rs`).
    lined: bool,
    /// The creatures that can be declared, each with what it can be aimed at: those the
    /// decision offers, in its order, then the ones that stand for one of those.
    able: Vec<(ObjectId, Vec<Subject>)>,
    /// Stacked attacker slots for which the engine offered `Opt::AttackAll`.
    attack_all_able: HashSet<ObjectId>,
    /// Stacked attacker slots declared via "Attack with all" (`ButtonId::Auto`).
    attack_all: HashSet<ObjectId>,
    /// Blockers the engine still offers after assigning their first block.
    repeatable: Vec<ObjectId>,
    /// The creatures declared and aimed, in the order they were.
    pairs: Vec<Pair>,
    /// The creatures declared whose aim the next click gives.
    aiming: Vec<ObjectId>,
    /// The prompt asks the aim alone, of creatures the engine has declared already: what
    /// they can be aimed at. A click on one answers.
    aims: Option<Vec<Subject>>,
    /// The buttons' words, `{picked}` still to fill.
    confirm: Msg,
    decline: Msg,
    auto: Msg,
    cancel: Msg,
}

impl Declare {
    /// The state the declaration `decision`, the open decision on `table`, opens in: nothing
    /// declared, or, where the engine asks an aim, its creatures awaiting one.
    pub(crate) fn open<L: Layout>(
        table: &Table<'_, L>,
        purpose: Purpose,
        decision: &DecisionView,
    ) -> Option<Declare> {
        let prompt = &decision.prompt;
        let d = table.d?;
        let (arrow, lined) = match purpose {
            Purpose::Attack => (Arrow::Attack, true),
            Purpose::Block => (Arrow::Block, true),
            _ => return None,
        };
        let mut declare = Declare {
            purpose,
            arrow,
            lined,
            able: Vec::new(),
            attack_all_able: HashSet::new(),
            attack_all: HashSet::new(),
            repeatable: Vec::new(),
            pairs: Vec::new(),
            aiming: Vec::new(),
            aims: None,
            confirm: prompt.words.confirm.clone(),
            decline: prompt.words.decline.clone(),
            auto: prompt.words.auto.clone(),
            cancel: prompt.words.cancel.clone(),
        };
        if prompt.part == PartName::Aim {
            declare.aiming.clone_from(&prompt.about);
            declare.aims = Some(aims(table, d));
            return Some(declare);
        }
        // What each creature offered can be aimed at is the engine's to say: its next
        // question, on a copy of the game in which every question is asked.
        for (i, candidate) in decision.candidates.iter().enumerate() {
            if let Candidate::AttackAll { slot } = candidate.option {
                declare.attack_all_able.insert(slot);
                continue;
            }
            let (Candidate::Attack { slot } | Candidate::Block { slot }) = candidate.option else {
                continue;
            };
            let mut copy = ahead::forced(table.s);
            let choice = Choice(u16::try_from(i).expect("at most 64 candidates"));
            let aim = ahead::answer(table, &mut copy, choice)
                .filter(|next| next.prompt.purpose == purpose && next.prompt.part == Part::Aim);
            let targets = aim.map_or_else(Vec::new, |aim| aims(table, &aim));
            if purpose == Purpose::Block
                && targets.len() > 1
                && let Some(next) = ahead::answer(table, &mut copy, Choice(0))
                && next.prompt.purpose == Purpose::Block
                && let Some(blocker) = L::Slot::from_num(slot.0)
                && options(&next).contains(&Opt::Block(blocker))
            {
                declare.repeatable.push(slot);
            }
            declare.able.push((slot, targets));
        }
        let offered: Vec<ObjectId> = declare.able.iter().map(|&(slot, _)| slot).collect();
        for (slot, stands_for) in table.stand_ins(&offered) {
            let aims = declare.aims_of(stands_for).to_vec();
            declare.able.push((slot, aims));
            if declare.repeatable.contains(&stands_for) {
                declare.repeatable.push(slot);
            }
        }
        Some(declare)
    }

    /// What the creature in `slot` can be aimed at.
    fn aims_of(&self, slot: ObjectId) -> &[Subject] {
        (self.able.iter())
            .find(|&&(able, _)| able == slot)
            .map_or(&[], |(_, aims)| aims)
    }

    /// A blocker can be aimed at each attacker only once.
    fn available_aims(&self, slot: ObjectId) -> impl Iterator<Item = Subject> + '_ {
        self.aims_of(slot)
            .iter()
            .copied()
            .filter(move |&to| !self.pairs.contains(&Pair { from: slot, to }))
    }

    /// What every creature awaiting an aim can be aimed at.
    fn open_aims(&self) -> Vec<Subject> {
        if let Some(aims) = &self.aims {
            return aims.clone();
        }
        let Some((&first, rest)) = self.aiming.split_first() else {
            return Vec::new();
        };
        self.available_aims(first)
            .filter(|aim| {
                rest.iter()
                    .all(|&slot| self.available_aims(slot).any(|to| to == *aim))
            })
            .collect()
    }

    fn declared(&self, slot: ObjectId) -> bool {
        self.aiming.contains(&slot) || self.pairs.iter().any(|pair| pair.from == slot)
    }

    /// Declares the creature in `slot`: aimed at once where it has one thing to aim at, and
    /// awaiting its aim otherwise. Attackers await theirs together, a blocker alone.
    fn declare(&mut self, slot: ObjectId) {
        let first_two = {
            let mut aims = self.available_aims(slot);
            (aims.next(), aims.next())
        };
        match first_two {
            (Some(to), None) => self.pairs.push(Pair { from: slot, to }),
            _ if self.purpose == Purpose::Block => self.aiming = vec![slot],
            _ => self.aiming.push(slot),
        }
    }

    pub(crate) fn click(&mut self, click: Click) -> Clicked {
        match click {
            Click::On { on } => self.click_on(on),
            Click::Button {
                button: ButtonId::Confirm,
            } if !self.pairs.is_empty() && self.aiming.is_empty() => {
                Clicked::Answers(self.run(self.pairs.clone()))
            }
            Click::Button {
                button: ButtonId::Decline,
            } if self.aims.is_none() => {
                if self.pairs.is_empty() && self.aiming.is_empty() {
                    return Clicked::Answers(self.run(Vec::new()));
                }
                // With a declaration in the making, the button takes it back.
                self.pairs.clear();
                self.aiming.clear();
                self.attack_all.clear();
                Clicked::Changed
            }
            Click::Button {
                button: ButtonId::Auto,
            } if !self.auto.is_empty() => {
                // As they lie on the table.
                let mut rest: Vec<ObjectId> = (self.able.iter().map(|&(slot, _)| slot))
                    .filter(|&slot| !self.declared(slot))
                    .collect();
                rest.sort_unstable();
                if rest.is_empty() {
                    return Clicked::Same;
                }
                for slot in rest {
                    if self.attack_all_able.contains(&slot) {
                        self.attack_all.insert(slot);
                    }
                    self.declare(slot);
                }
                Clicked::Changed
            }
            _ => Clicked::Same,
        }
    }

    fn click_on(&mut self, on: Subject) -> Clicked {
        if self.open_aims().contains(&on) {
            // The engine has declared them: the aim is all it asks.
            if self.aims.is_some() {
                let steps = [Step::Among(Part::Aim, vec![on])];
                return Clicked::Answers(Run::new(self.purpose, steps));
            }
            for from in self.aiming.drain(..) {
                self.pairs.push(Pair { from, to: on });
            }
            return Clicked::Changed;
        }
        let Subject::Object { slot } = on else {
            return Clicked::Same;
        };
        if self.aims.is_some() {
            return Clicked::Same;
        }
        if self.declared(slot) {
            if self.repeatable.contains(&slot) {
                if self.aiming.contains(&slot) {
                    self.aiming.retain(|&aiming| aiming != slot);
                    return Clicked::Changed;
                }
                if self.available_aims(slot).next().is_some() {
                    self.declare(slot);
                    return Clicked::Changed;
                }
            }
            self.aiming.retain(|&aiming| aiming != slot);
            self.pairs.retain(|pair| pair.from != slot);
            self.attack_all.remove(&slot);
            return Clicked::Changed;
        }
        if !self.able.iter().any(|&(able, _)| able == slot) {
            return Clicked::Same;
        }
        self.declare(slot);
        Clicked::Changed
    }

    /// The picks that declare `pairs`, and the end.
    fn run(&self, pairs: Vec<Pair>) -> Run {
        let steps = [
            (!pairs.is_empty()).then(|| Step::Aimed(Aims::new(pairs, self.attack_all.clone()))),
            Some(Step::One(Part::Pick, Want::Done)),
        ];
        Run::new(self.purpose, steps.into_iter().flatten())
    }

    pub(crate) fn show(&self, view: &mut PromptView) {
        let marked = |mark: Mark| move |on: Subject| Marked { on, mark };
        let card = |slot: ObjectId| Subject::Object { slot };
        let mut marked_as_declared = HashSet::new();
        let declared = (self.pairs.iter().map(|pair| pair.from))
            .chain(self.aiming.iter().copied())
            .filter(|&slot| marked_as_declared.insert(slot))
            .map(card);
        let able = (self.able.iter().map(|&(slot, _)| slot))
            .filter(|&slot| !self.declared(slot))
            .map(card);
        view.marks = (declared.map(marked(Mark::Selected)))
            .chain(able.map(marked(Mark::Eligible)))
            .chain(self.open_aims().into_iter().map(marked(Mark::Eligible)))
            .collect();
        let count = marked_as_declared.len();
        view.buttons = if self.aims.is_some() {
            Vec::new()
        } else if count == 0 {
            let all = !self.auto.is_empty();
            let auto = all.then(|| labelled(ButtonId::Auto, self.auto.clone(), true, true));
            let none = labelled(ButtonId::Decline, self.decline.clone(), true, !all);
            auto.into_iter().chain([none]).collect()
        } else {
            let confirm = counted(&self.confirm, count, 0);
            let aimed = self.aiming.is_empty();
            vec![
                labelled(ButtonId::Confirm, confirm, aimed, aimed),
                labelled(ButtonId::Decline, self.cancel.clone(), true, false),
            ]
        };
        view.body = ShapeBody::Declare {
            arrow: self.arrow,
            pairs: self.pairs.clone(),
            lined: self.lined,
            aiming: self.aiming.clone(),
        };
    }
}

/// What the creatures the aim `d` on `table` asks about can be aimed at: the candidates in
/// its order, then the attackers that stand for one of those (the engine offers one of
/// identical attackers, architecture §7.2).
fn aims<L: Layout>(table: &Table<'_, L>, d: &Decision<L>) -> Vec<Subject> {
    let mut aims = Vec::new();
    let mut attackers = Vec::new();
    for option in options(d) {
        match option {
            Opt::Defender(None) => aims.push(Subject::Player {
                player: Side::OPPONENT,
            }),
            Opt::Defender(Some(slot)) => aims.push(Subject::Object {
                slot: ObjectId(slot.num()),
            }),
            Opt::Object(slot) => attackers.push(ObjectId(slot.num())),
            _ => {}
        }
    }
    let twins = table.stand_ins(&attackers);
    (aims.into_iter())
        .chain(attackers.iter().map(|&slot| Subject::Object { slot }))
        .chain((twins.iter()).map(|&(slot, _)| Subject::Object { slot }))
        .collect()
}

/// The picks of a declaration, still to be made: each creature as the engine offers it, then
/// what it is aimed at where the engine asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Aims {
    /// The declarations still to make.
    left: Vec<Pair>,
    /// Stacked attacker slots declared via "Attack with all" (`Opt::AttackAll`).
    attack_all: HashSet<ObjectId>,
    /// The one whose creature was just picked: the engine asks its aim next, unless it has
    /// one answer.
    aiming: Option<Pair>,
    /// For each attacker a blocker was aimed at, the one the engine took for it. Of identical
    /// attackers it offers one, and once blocked that one is told apart from its twins
    /// ([CR 509.1h](https://yawgatog.com/resources/magic-rules/#R5091h): "An attacking
    /// creature with one or more creatures declared as blockers for it becomes a blocked
    /// creature"), so the blockers aimed at one attacker after the first follow the first.
    taken: Vec<(ObjectId, ObjectId)>,
}

impl Aims {
    fn new(pairs: Vec<Pair>, attack_all: HashSet<ObjectId>) -> Aims {
        Aims {
            left: pairs,
            attack_all,
            aiming: None,
            taken: Vec::new(),
        }
    }

    /// Whether every declaration is made.
    pub(crate) fn is_spent(&self) -> bool {
        self.left.is_empty() && self.aiming.is_none()
    }

    /// Notes that the engine took the attacker in `took` for the one in `aimed`, and so will
    /// take the other for the first where the two differ.
    fn take(&mut self, aimed: ObjectId, took: ObjectId) {
        self.taken
            .retain(|&(from, _)| from != aimed && from != took);
        self.taken.push((aimed, took));
        if aimed != took {
            self.taken.push((took, aimed));
        }
    }

    /// The pick this makes at `d`, whose candidates are `options`, in the game `s`: at a pick
    /// of a creature, the first the engine offers that is declared, or else stands in the
    /// place of one that is; at an aim, what that creature was aimed at.
    pub(crate) fn answer<L: Layout>(
        &mut self,
        s: &State<L>,
        d: &Decision<L>,
        options: &[Opt<L>],
    ) -> Option<usize> {
        let card = |slot: ObjectId| Subject::Object { slot };
        match d.prompt.part {
            Part::Pick => {
                // An aim the engine did not ask had one answer: the attacker its blocker is
                // just blocked.
                if let Some(pair) = self.aiming.take()
                    && let Subject::Object { slot: aimed } = pair.to
                    && let Some(blocker) = L::Slot::from_num(pair.from.0)
                    && let Some(took) = s.object(blocker).blocked_attackers().iter().last()
                {
                    self.take(aimed, ObjectId(took.num()));
                }
                let itself = |pair: &Pair| {
                    if self.attack_all.contains(&pair.from)
                        && let Some(i) = options
                            .iter()
                            .position(|o| matches!(*o, Opt::AttackAll(s) if s.num() == pair.from.0))
                    {
                        return Some(i);
                    }
                    named(s, d, options, card(pair.from))
                };
                let stands = |pair: &Pair| alike(s, options, card(pair.from));
                let first = |found: &dyn Fn(&Pair) -> Option<usize>| {
                    (self.left.iter().enumerate())
                        .filter_map(|(at, pair)| Some((found(pair)?, at)))
                        .min()
                };
                let (found, at) = first(&itself).or_else(|| first(&stands))?;
                self.aiming = Some(self.left.remove(at));
                Some(found)
            }
            Part::Aim => {
                let pair = self.aiming.take()?;
                let Subject::Object { slot: aimed } = pair.to else {
                    return named(s, d, options, pair.to);
                };
                let taken = (self.taken.iter()).find(|&&(from, _)| from == aimed);
                if let Some(&(_, took)) = taken {
                    return named(s, d, options, card(took));
                }
                let found = named(s, d, options, pair.to).or_else(|| alike(s, options, pair.to))?;
                if let Opt::Object(took) = options[found] {
                    self.take(aimed, ObjectId(took.num()));
                }
                Some(found)
            }
            _ => None,
        }
    }
}
