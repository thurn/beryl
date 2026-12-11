//! The pick shape: objects picked one click at a time, where they lie or from a tray.
//!
//! A priority is a pick of what to use ([`Priority`]). A choice of targets, an untap of lands,
//! a choice among permanents and a choice of cards from a hand, a library or a graveyard
//! (`zone.rs`) are picks of objects ([`Objects`]): each click picks or unpicks one, and the
//! prompt answers by a button, or by the click itself where one object on the table is all it
//! takes. A division of combat damage is a pick of the blockers that die ([`Damage`]).

mod damage;
mod priority;
mod tabs;
mod target_words;
mod types;
mod untap;
mod zone;

use vellum_card::DistinctTypes;
use vellum_engine::card::{Part, Purpose, Types};
use vellum_engine::{Layout, SlotId as _, target_takes};
use vellum_messages::Msg;

use self::damage::Damage;
use self::priority::Priority;
use self::tabs::Tabs;
use super::held::{Clicked, Run, Step, Table, Want, labelled, offered};
use super::wording::counted;
use super::{ButtonId, Click, Lies, Marked, PartName, PromptButton, PromptView, ShapeBody};
use crate::protocol::ObjectId;
use crate::protocol::{Candidate, DecisionView, ObjectView, Side, TargetRef, ZoneName};
use crate::script::{Mark, Subject};

/// The state of a prompt of the pick shape.
#[derive(Clone, Debug)]
pub(crate) enum Pick {
    Priority(Box<Priority>),
    Objects(Box<Objects>),
    Damage(Damage),
}

impl Pick {
    /// The state the prompt for `purpose` of `decision`, the open decision on `table`, opens
    /// in, if it is a pick whose state the session holds.
    pub(crate) fn open<L: Layout>(
        table: &Table<'_, L>,
        purpose: Purpose,
        decision: &DecisionView,
    ) -> Option<Pick> {
        let prompt = &decision.prompt;
        // Three purposes are answered in forms of their own: a priority by what a card can
        // do, a division of damage by the blockers that die, targets by objects and players
        // with a count. Every other pick is of cards, and where they lie says how it is
        // made, never what it is for: a purpose added to the list is held with no entry here
        //.
        let hidden = matches!(
            prompt.from.map(|lies| lies.zone),
            Some(ZoneName::Hand | ZoneName::Library)
        );
        let from_zone = || {
            Objects::from_zone(table, purpose, decision)
                .map(Box::new)
                .map(Pick::Objects)
        };
        match (purpose, prompt.part) {
            (Purpose::Priority, _) => {
                Some(Pick::Priority(Box::new(Priority::open(table, decision))))
            }
            (Purpose::CombatDamage, _) => Damage::open(table, decision).map(Pick::Damage),
            // An ability on the stack is named on the table by a number the script gives it,
            // which this state has no way to learn: a choice that offers one is answered by
            // the candidates' buttons.
            (
                Purpose::Target | Purpose::Retarget | Purpose::ChangeTarget,
                PartName::Count | PartName::Pick,
            ) if (decision.candidates.iter())
                .any(|c| matches!(c.option, Candidate::Ability { .. })) =>
            {
                None
            }
            (
                Purpose::Target | Purpose::Retarget | Purpose::ChangeTarget,
                PartName::Count | PartName::Pick,
            ) => Some(Pick::Objects(Box::new(Objects::targets(table, decision)))),
            (Purpose::Target | Purpose::Retarget | Purpose::ChangeTarget, _) => None,
            // A yes or no before a pick of permanents is the pick, picked where they lie, as
            // Arena's "Sacrifice a creature?" over Decline and Submit 0 (`XYkigNjhINU 33:11.0`).
            (_, PartName::Whether)
                if prompt.from.map(|lies| lies.zone) == Some(ZoneName::Battlefield) =>
            {
                Some(Pick::Objects(Box::new(Objects::on_table(
                    table, purpose, decision,
                ))))
            }
            // A yes or no before the picks, and cards of a hand or a library: looked over
            // and confirmed (`zone.rs`). A cost's cards are too, whose graveyard the engine
            // takes them from in its own order.
            (_, PartName::Whether | PartName::Instead)
            | (Purpose::ExileCost | Purpose::ExileOtherCost | Purpose::Delve, _) => from_zone(),
            (_, PartName::Pick) if hidden => from_zone(),
            (_, PartName::Pick) => Some(Pick::Objects(Box::new(Objects::on_table(
                table, purpose, decision,
            )))),
            _ => None,
        }
    }

    pub(crate) fn click(&mut self, click: Click) -> Clicked {
        match self {
            Pick::Priority(priority) => priority.click(click),
            Pick::Objects(objects) => objects.click(click),
            Pick::Damage(damage) => damage.click(click),
        }
    }

    pub(crate) fn reword(&mut self, decision: &DecisionView) {
        if let Pick::Priority(priority) = self {
            priority.reword(decision);
        }
    }

    /// Writes the state into `view`: its marks, its buttons and the shape's own.
    pub(crate) fn show(&self, view: &mut PromptView) {
        match self {
            Pick::Priority(priority) => priority.show(view),
            Pick::Objects(objects) => objects.show(view),
            Pick::Damage(damage) => damage.show(view),
        }
    }
}

/// A pick of objects: targets, or cards and permanents chosen for an effect.
#[derive(Clone, Debug)]
pub(crate) struct Objects {
    purpose: Purpose,
    /// What the prompt asks as it opened.
    title: Msg,
    /// What a click can pick: what the decision offers, in its order, then the cards that
    /// stand for one of those ([`Table::stand_ins`]).
    eligible: Vec<Subject>,
    /// The cards laid out to pick from; empty when they are picked where they lie.
    tray: Vec<ObjectId>,
    /// The tabs of a browser that shows one zone at a time, with the one shown: targets in
    /// either player's graveyard, or cards from two zones of the player who chooses.
    tabs: Option<Tabs>,
    /// The card types of each pick in a choice that takes one card of each type.
    type_picks: Vec<(ObjectId, Types)>,
    /// For a graveyard cost that asks for this many card types among the cards exiled, which
    /// may be any number: the picks' card types are `type_picks`, and the prompt answers once
    /// the cards picked have that many.
    types_need: Option<u8>,
    least: u16,
    most: u16,
    picked: Vec<Subject>,
    /// What the run opens with, before its picks.
    opens: Opens,
    /// The decision offers an end to the picks, which the run ends with.
    ends: bool,
    /// The prompt answers by its button alone, never by a click on a card: the cards are not
    /// on the table for every player to see, and a card clicked is looked over first.
    confirmed: bool,
    /// The cards lie in a pile the engine takes them from in order (`zone.rs`).
    pile: Option<zone::Pile>,
    /// For targets: those the viewer controls, which a pick marks as theirs.
    friendly: Option<Vec<Subject>>,
    /// Those the prompt asks about before it answers with them, each with its question.
    warned: Vec<(Subject, Msg)>,
    /// The pick waits for the prompt's button, which confirms it: what the prompt says of
    /// each while it is the one picked. Empty where a click on one answers.
    aimed: Vec<(Subject, Msg)>,
    /// The buttons' words, with the number picked and the number it takes still to add
    /// ([`counted`]).
    confirm: Msg,
    several: Msg,
    decline: Msg,
    /// The caption for taking back this cast, when the session can still do so.
    cancel: Option<Msg>,
    /// Triggered "you may ... target ..." ability: Decline picks a legal target to put the
    /// ability on the stack and records `No` for its resolution `May`.
    may_target: bool,
}

/// What a pick's run opens with, before the picks of its objects.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Opens {
    /// Nothing: the picks are all there is.
    Picks,
    /// The number picked: a count of targets
    /// ([CR 601.2c](https://yawgatog.com/resources/magic-rules/#R6012c): "If the spell has a
    /// variable number of targets, the player announces how many targets they will choose
    /// before they announce those targets").
    Count,
    /// Whether to pick at all: yes with something picked, no with nothing.
    Whether,
    /// Whether to answer with one of these alone in place of the picks the prompt takes: yes
    /// with one of them picked and nothing else, no otherwise
    /// ([CR 118.12](https://yawgatog.com/resources/magic-rules/#R11812): "Some spells,
    /// activated abilities, and triggered abilities read, '[Do something]. If [a player]
    /// [does, doesn't, or can't], [effect].' Or '[A player] may [do something]. If [that
    /// player] [does, doesn't, or can't], [effect].'").
    Instead(Vec<Subject>),
}

fn card(slot: ObjectId) -> Subject {
    Subject::Object { slot }
}

fn object(view: &[ObjectView], slot: ObjectId) -> Option<&ObjectView> {
    view.iter().find(|o| o.slot == slot)
}

/// Lay out targets in piles, where the table shows only the top card or no cards.
fn target_tray(eligible: &[Subject], objects: &[ObjectView]) -> Vec<ObjectId> {
    eligible
        .iter()
        .filter_map(|&on| {
            let Subject::Object { slot } = on else {
                return None;
            };
            let zone = object(objects, slot)?.zone;
            (!matches!(
                zone,
                ZoneName::Battlefield | ZoneName::Stack | ZoneName::Hand
            ))
            .then_some(slot)
        })
        .collect()
}

impl Objects {
    /// A choice of targets, opening at its count or at its first target. A count is taken
    /// with the targets: the player picks them and the run announces how many.
    fn targets<L: Layout>(table: &Table<'_, L>, decision: &DecisionView) -> Objects {
        let prompt = &decision.prompt;
        let counted = prompt.part == PartName::Count;
        let (mut eligible, counts) = offered_targets(decision);
        let retarget = prompt.purpose == Purpose::Retarget;
        with_stand_ins(table, &mut eligible);
        let all = u16::try_from(eligible.len()).unwrap_or(u16::MAX);
        let (least, most) = if counted {
            let (lo, hi) = (counts.iter().min(), counts.iter().max());
            let most = u16::from(hi.copied().unwrap_or(0)).min(all);
            (u16::from(lo.copied().unwrap_or(0)).min(most), most)
        } else {
            let most = table.record.most.max(1).min(all);
            (most, most)
        };
        let objects = &table.view.objects;
        let of = |on: Subject| match on {
            Subject::Object { slot } => object(objects, slot),
            _ => None,
        };
        let yours = |on: &Subject| match *on {
            Subject::Player { player } => player == Side::YOU,
            on => of(on).is_some_and(|o| o.controller == Side::YOU),
        };
        // What the prompt says of `on` in the words `words` gives for its name.
        let says = |on: Subject, words: fn(Option<&str>) -> Msg| {
            (on, words(of(on).and_then(|o| o.name.as_deref())))
        };
        let friendly: Vec<Subject> = eligible.iter().copied().filter(yours).collect();
        // UI Conventions, exception 7: a removal aimed at the viewer's own permanent, or a
        // counter at their own spell, is asked about first. The engine says whether the
        // effect whose target is being chosen would take the object.
        let taken = |on: &Subject| match *on {
            Subject::Object { slot } => L::Slot::from_num(slot.0)
                .is_some_and(|slot| target_takes(table.shown, table.t, slot)),
            _ => false,
        };
        let warned = (friendly.iter().copied())
            .filter(taken)
            .map(|on| says(on, target_words::own_target))
            .collect();
        // Among two or more spells on the stack, the pick waits for the button, as in Arena's
        // browser of the stack, and none opens picked (UI Conventions, "Targeting a spell"):
        // a click on a spell picks it, and one on another takes its place.
        let spell = |&on: &Subject| of(on).is_some_and(|o| o.zone == ZoneName::Stack);
        let browsed = !counted && most == 1 && eligible.len() > 1 && eligible.iter().all(spell);
        let aimed: Vec<_> = (eligible.iter().copied())
            .filter(|_| browsed)
            .map(|on| says(on, target_words::aimed))
            .collect();
        let title = if retarget
            && eligible
                .iter()
                .all(|on| matches!(on, Subject::Player { .. }))
        {
            Msg::prompt_retarget_player()
        } else if browsed {
            target_words::aimed(None)
        } else {
            prompt.title.clone()
        };
        let tray = target_tray(&eligible, objects);
        let tabs = (tray.len() == eligible.len())
            .then(|| Tabs::graveyards(table, &tray))
            .flatten();
        // A target chosen while casting or activating offers Cancel, as Arena's target prompt
        // does beside Submit 0 ("Target a creature.", `0VsYGs88NXA 25:33.5`).
        let cancel = decision.cancellable.then(|| prompt.words.cancel.clone());
        let may_target = !counted
            && !retarget
            && least == 1
            && most == 1
            && (table.s.stack().last())
                .and_then(|e| e.ability_in(table.t))
                .is_some_and(|a| a.declined_at_targets().is_some());
        Objects {
            purpose: prompt.purpose,
            title,
            eligible,
            tray,
            tabs,
            type_picks: Vec::new(),
            types_need: None,
            least,
            most,
            picked: Vec::new(),
            opens: if counted { Opens::Count } else { Opens::Picks },
            ends: false,
            confirmed: false,
            pile: None,
            friendly: Some(friendly),
            warned,
            aimed,
            confirm: prompt.words.confirm.clone(),
            several: prompt.words.counted.clone(),
            cancel,
            decline: if may_target {
                Msg::prompt_decline()
            } else {
                prompt.words.decline.clone()
            },
            may_target,
        }
    }

    /// A choice among cards and permanents for an effect or a rule: an untap of lands, the
    /// legend to keep, a card. Permanents and spells are picked where they lie, as Arena picks
    /// the lands of an untap on the battlefield however many there are. Cards in any other zone
    /// — a graveyard, exile, a hand or a library — are laid out in a tray so every eligible
    /// card is shown prominently, as Arena's "Choose One" browser shows cards exiled with
    /// Currency Converter (`WCknTZNbraE 53:53.0`, `5UHzpVvUkfI 25:17.0`, `3sEoP_s4DQE 27:06.0`).
    fn on_table<L: Layout>(
        table: &Table<'_, L>,
        purpose: Purpose,
        decision: &DecisionView,
    ) -> Objects {
        let prompt = &decision.prompt;
        // A yes or no picks among the permanents it is about.
        let whether = prompt.part == PartName::Whether;
        let offered = if whether {
            prompt.about.clone()
        } else {
            offered(decision)
        };
        let ends = (decision.candidates.iter()).any(|c| c.option == Candidate::Done);
        let objects = &table.view.objects;
        let zone = |&slot: &ObjectId| object(objects, slot).map(|o| o.zone);
        let shown = |slot| matches!(zone(slot), Some(ZoneName::Battlefield | ZoneName::Stack));
        let mut eligible: Vec<Subject> = offered.iter().copied().map(card).collect();
        with_stand_ins(table, &mut eligible);
        let tray = if offered.iter().all(shown) {
            Vec::new()
        } else {
            eligible
                .iter()
                .filter_map(|&on| match on {
                    Subject::Object { slot } => Some(slot),
                    _ => None,
                })
                .collect()
        };
        let all = u16::try_from(eligible.len()).unwrap_or(u16::MAX);
        let most = table.record.most.max(1).min(all);
        let picked = if purpose == Purpose::Untap {
            untap::opening(table, &eligible, usize::from(most))
        } else {
            Vec::new()
        };
        Objects {
            purpose,
            title: prompt.title.clone(),
            eligible,
            tray,
            tabs: None,
            type_picks: Vec::new(),
            types_need: None,
            least: if ends || whether { 0 } else { most },
            most,
            picked,
            opens: if whether {
                Opens::Whether
            } else {
                Opens::Picks
            },
            ends,
            confirmed: matches!(
                purpose,
                Purpose::ReturnToHandCost
                    | Purpose::ExileCost
                    | Purpose::ExileOtherCost
                    | Purpose::Delve
                    | Purpose::KeepByType
            ),
            pile: None,
            friendly: None,
            warned: Vec::new(),
            aimed: Vec::new(),
            confirm: prompt.words.confirm.clone(),
            several: prompt.words.counted.clone(),
            decline: prompt.words.decline.clone(),
            cancel: (matches!(
                purpose,
                Purpose::ReturnToHandCost
                    | Purpose::ExileCost
                    | Purpose::ExileOtherCost
                    | Purpose::Delve
                    | Purpose::Sacrifice
            ) && decision.cancellable)
                .then(|| prompt.words.cancel.clone()),
            may_target: false,
        }
    }

    /// Whether a click on an object answers: one object, with no end to the picks offered, in
    /// a prompt whose pick does not wait for its button. A target answers wherever it is picked;
    /// another card only where it lies on the table, since a tray's cards and a hand's are
    /// looked over first.
    fn answers_by_click(&self) -> bool {
        let lies = (self.tray.is_empty() && !self.confirmed) || self.friendly.is_some();
        self.most == 1
            && lies
            && !self.ends
            && self.aimed.is_empty()
            && self.purpose != Purpose::Retarget
    }

    /// Whether one of the cards the prompt takes alone in place of its picks is all that is
    /// picked.
    fn alone(&self) -> bool {
        match (&self.opens, &self.picked[..]) {
            (Opens::Instead(about), [one]) => about.contains(one),
            _ => false,
        }
    }

    /// What `of` says of the one object picked, if it says anything of it.
    fn says<'a>(&self, of: &'a [(Subject, Msg)]) -> Option<&'a Msg> {
        let picked = self.picked.first()?;
        let (_, says) = of.iter().find(|(on, _)| on == picked)?;
        Some(says)
    }

    /// The question the prompt is asking about its pick, if it is: the pick is one it asks
    /// about before a click answers with it.
    fn asking(&self) -> Option<&Msg> {
        self.says(&self.warned).filter(|_| self.answers_by_click())
    }

    /// Whether the prompt may answer with nothing: no target, no pick where the decision
    /// offers an end, or a no to whether to pick at all.
    fn declines(&self) -> bool {
        match self.opens {
            Opens::Whether => true,
            Opens::Count => self.ends || self.least == 0,
            Opens::Picks | Opens::Instead(_) => {
                self.ends || self.may_target || self.purpose == Purpose::Retarget
            }
        }
    }

    /// What the button that answers with what is picked says with `picked` of them picked.
    fn confirm_label(&self, picked: usize) -> Msg {
        // A browser of one zone at a time may have words of its own, with no count.
        if let Some(words) = self.tabs.as_ref().and_then(Tabs::confirm) {
            return words;
        }
        let words = if self.most > 1 && !self.several.is_empty() {
            &self.several
        } else {
            &self.confirm
        };
        counted(words, picked, self.most)
    }

    /// What the button that answers with nothing says: where it is a submit, with none picked,
    /// which its message carries.
    fn decline_label(&self) -> Msg {
        self.decline.clone()
    }

    /// Whether the button that answers with what is picked is the one that answers with
    /// nothing too: the prompt may, and the words for it are that button's with none picked.
    /// Arena has the one button, "Submit 0", enabled with nothing picked ("Untap up to two
    /// lands.", `gIhJjyoJ0_M 20:07.0`), so two that read alike are never shown.
    fn submits_none(&self) -> bool {
        !self.may_target
            && self.declines()
            && !self.answers_by_click()
            && counted(&self.confirm, 0, 0) == counted(&self.decline, 0, 0)
    }

    /// Whether what is picked answers the prompt.
    fn ready(&self) -> bool {
        if let Some(need) = self.types_need {
            return self.types_among(None).0.count_ones() >= u32::from(need);
        }
        let picked = self.picked.len();
        // An optional discard offers both Submit 0 and Decline.
        let optional_discard = self.purpose == Purpose::Discard && self.ends;
        let enough = (usize::from(self.least)..=usize::from(self.most)).contains(&picked)
            && (picked > 0
                || !self.declines()
                || self.submits_none()
                || optional_discard
                || self.purpose == Purpose::TakeByType);
        enough || self.alone()
    }

    /// Cards that cannot be assigned a type distinct from the cards already picked.
    fn blocked_by_picks(&self, matching: DistinctTypes) -> impl Iterator<Item = ObjectId> + '_ {
        self.type_picks.iter().filter_map(move |&(slot, types)| {
            (self.purpose == Purpose::TakeByType
                && !self.picked.contains(&card(slot))
                && !matching.accepts(types))
            .then_some(slot)
        })
    }

    fn matched_types(&self) -> DistinctTypes {
        let mut matching = DistinctTypes::default();
        for &(slot, types) in &self.type_picks {
            if self.purpose == Purpose::TakeByType && self.picked.contains(&card(slot)) {
                let added = matching.try_add(types);
                debug_assert!(added);
            }
        }
        matching
    }

    fn pick(&mut self, on: Subject) -> Clicked {
        if !self.eligible.contains(&on)
            || (self.tabs.as_ref()).is_some_and(|tabs| tabs.picks_shown_only() && !tabs.shows(on))
        {
            return Clicked::Same;
        }
        if let Some(at) = self.picked.iter().position(|&p| p == on) {
            self.picked.remove(at);
            return Clicked::Changed;
        }
        if self.blocked_by_types().any(|slot| card(slot) == on) {
            return Clicked::Same;
        }
        if self.purpose == Purpose::TakeByType
            && self
                .blocked_by_picks(self.matched_types())
                .any(|slot| card(slot) == on)
        {
            return Clicked::Same;
        }
        if self.most == 1 {
            // Another pick takes the place of the one made.
            self.picked = vec![on];
            return if self.answers_by_click() && self.asking().is_none() {
                Clicked::Answers(self.run())
            } else {
                Clicked::Changed
            };
        }
        if self.picked.len() >= usize::from(self.most) {
            return Clicked::Same;
        }
        self.picked.push(on);
        Clicked::Changed
    }

    fn click(&mut self, click: Click) -> Clicked {
        match click {
            Click::On { on } => self.pick(on),
            Click::Button {
                button: ButtonId::ShowZone { player, zone },
            } => (self.tabs.as_mut())
                .map_or(Clicked::Same, |tabs| tabs.switch(Lies { player, zone })),
            Click::Button {
                button: ButtonId::Confirm,
            } if self.asking().is_some() || (!self.answers_by_click() && self.ready()) => {
                Clicked::Answers(self.run())
            }
            // The pick asked about is taken back.
            Click::Button {
                button: ButtonId::Decline,
            } if self.asking().is_some() => {
                self.picked.clear();
                Clicked::Changed
            }
            Click::Button {
                button: ButtonId::Decline,
            } if self.purpose == Purpose::Retarget => {
                // The kept target may have left the stack and have no table element.
                Clicked::Answers(Run::new(self.purpose, [Step::Index(0)]))
            }
            Click::Button {
                button: ButtonId::Decline,
            } if self.may_target => {
                // Magic rules require choosing a legal target to put the trigger on the stack;
                // the session remembers the player declined and answers `No` on resolution.
                if let Some(&first) = self.eligible.first() {
                    self.picked = vec![first];
                }
                Clicked::Answers(self.run().with_may_answer(false))
            }
            Click::Button {
                button: ButtonId::Decline,
            } if self.declines() && !self.submits_none() => {
                self.picked.clear();
                Clicked::Answers(self.run())
            }
            _ => Clicked::Same,
        }
    }

    /// The picks that answer with what is picked: what the run opens with (the count, or the
    /// yes or no), each object as the engine offers it, and the end where the decision offers
    /// one and more could be picked.
    fn run(&self) -> Run {
        let count = u8::try_from(self.picked.len()).expect("at most 255 picks");
        let yes = |yes: bool| if yes { Want::Yes } else { Want::No };
        let opens = match &self.opens {
            Opens::Picks => None,
            Opens::Count => Some(Step::One(Part::Count, Want::Number(u64::from(count)))),
            Opens::Whether => Some(Step::One(Part::Whether, yes(count > 0))),
            Opens::Instead(_) => Some(Step::One(Part::Instead, yes(self.alone()))),
        };
        let picks = match &self.pile {
            Some(pile) => Step::InTurn(Part::Pick, pile.asked(&self.picked)),
            None => Step::Among(Part::Pick, self.picked.clone()),
        };
        let steps = [
            opens,
            (!self.picked.is_empty()).then_some(picks),
            // The engine asks for no end once it has as many as the prompt takes.
            ((self.ends || self.types_need.is_some())
                && self.picked.len() < usize::from(self.most))
            .then_some(Step::One(Part::Pick, Want::Done)),
        ];
        let run = Run::new(self.purpose, steps.into_iter().flatten());
        if self.may_target {
            run.with_may_answer(true)
        } else {
            run
        }
    }

    fn show(&self, view: &mut PromptView) {
        let asking = self.asking();
        // A pick that waits for its button is asked about in its title, and that button
        // answers.
        let confirming = self.says(&self.warned).filter(|_| !self.aimed.is_empty());
        view.title = (asking.or(confirming))
            .or_else(|| self.says(&self.aimed))
            .map_or_else(|| self.title.clone(), Msg::clone);
        // Past the most, a click picks nothing more; with one to pick, it picks another.
        let open = self.most == 1 || self.picked.len() < usize::from(self.most);
        let tray = (self.tabs.as_ref()).map_or(self.tray.as_slice(), Tabs::cards);
        let hand = view.from.is_some_and(|lies| lies.zone == ZoneName::Hand);
        let ineligible: Vec<_> = tray
            .iter()
            .copied()
            .filter(|&slot| (hand || self.tabs.is_some()) && !self.eligible.contains(&card(slot)))
            .collect();
        let mut blocked: Vec<_> = (self.blocked_by_picks(self.matched_types()))
            .chain(self.blocked_by_types())
            .collect();
        if let Some(need) = self.types_need {
            view.subtitle = Msg::prompt_exile_card_types_progress(
                i64::from(self.types_among(None).0.count_ones()),
                i64::from(need),
            );
        }
        view.marks = (self.eligible.iter())
            .filter_map(|&on| {
                if (self.tabs.as_ref()).is_some_and(|tabs| !tabs.shows(on)) {
                    return None;
                }
                if matches!(on, Subject::Object { slot } if blocked.contains(&slot)) {
                    return Some(Marked {
                        on,
                        mark: Mark::Blocked,
                    });
                }
                let mark = match (self.picked.contains(&on), &self.friendly) {
                    (true, None) => Mark::Selected,
                    (true, Some(friendly)) if friendly.contains(&on) => Mark::FriendlyTarget,
                    (true, Some(_)) => Mark::HostileTarget,
                    (false, _) if open => Mark::Eligible,
                    (false, _) => return None,
                };
                Some(Marked { on, mark })
            })
            .collect();
        // A card the pick cannot take is marked blocked too, so a click on it is refused the
        // same way as a click on a card an earlier pick rules out.
        view.marks.extend(ineligible.iter().map(|&slot| Marked {
            on: Subject::Object { slot },
            mark: Mark::Blocked,
        }));
        view.buttons = if asking.is_some() {
            vec![
                labelled(ButtonId::Confirm, Msg::prompt_own_target_yes(), true, false),
                labelled(ButtonId::Decline, Msg::prompt_own_target_no(), true, true),
            ]
        } else {
            self.buttons()
        };
        if let Some(tabs) = &self.tabs {
            tabs.show(view, self.answers_by_click());
        }
        blocked.extend(ineligible);
        view.body = ShapeBody::Pick {
            tray: tray.to_vec(),
            least: self.least,
            most: self.most,
            picked: self.picked.clone(),
            warned: self.warned.iter().map(|&(on, _)| on).collect(),
            blocked,
        };
    }

    /// The confirm button, where a click on an object does not answer, and the button that
    /// answers with nothing, where the prompt may and the confirm button does not.
    fn buttons(&self) -> Vec<PromptButton> {
        let mut buttons = Vec::new();
        if let Some(cancel) = &self.cancel {
            buttons.push(labelled(ButtonId::Cancel, cancel.clone(), true, false));
        }
        let confirms = !self.answers_by_click();
        let ready = self.ready();
        // A required sacrifice and a target with no Submit 0 of its own show a disabled one
        // until a click answers, so the target step reads as its own prompt before a cost's.
        let target = self.friendly.is_some() && (!self.declines() || self.may_target);
        if confirms || self.purpose == Purpose::Sacrifice || target {
            let label = self.confirm_label(self.picked.len());
            let enabled = confirms && ready;
            // A distinct-type pick can submit at any count. Arena emphasizes Submit
            // once the last distinct type is picked (krskVfn2v5Q 23:52.0).
            let primary = enabled
                && (self.purpose != Purpose::TakeByType
                    || self.picked.len() == usize::from(self.most));
            buttons.push(labelled(ButtonId::Confirm, label, enabled, primary));
        }
        if self.declines() && !self.submits_none() {
            let primary = confirms && !ready;
            buttons.push(labelled(
                ButtonId::Decline,
                self.decline_label(),
                true,
                primary,
            ));
        }
        buttons
    }
}

/// What `decision`, a choice of targets, offers to target, in its order, and the numbers of
/// targets it offers to announce: at a count, what each count lets the first target be.
fn offered_targets(decision: &DecisionView) -> (Vec<Subject>, Vec<u8>) {
    let (mut offered, mut counts) = (Vec::new(), Vec::new());
    let mut offer = |on: Subject| {
        if !offered.contains(&on) {
            offered.push(on);
        }
    };
    for candidate in &decision.candidates {
        match candidate.option {
            Candidate::Object { slot } => offer(card(slot)),
            Candidate::Player { player } => offer(Subject::Player { player }),
            Candidate::Number { n } => counts.push(u8::try_from(n).unwrap_or(u8::MAX)),
            _ => {}
        }
        for target in &candidate.targets {
            offer(match *target {
                TargetRef::Object { slot } => card(slot),
                TargetRef::Player { player } => Subject::Player { player },
                TargetRef::Ability { .. } => continue,
            });
        }
    }
    (offered, counts)
}

/// Adds to `eligible`, what a decision offers, the cards that stand for one of its objects
/// ([`Table::stand_ins`]).
fn with_stand_ins<L: Layout>(table: &Table<'_, L>, eligible: &mut Vec<Subject>) {
    let offered: Vec<ObjectId> = (eligible.iter())
        .filter_map(|on| match *on {
            Subject::Object { slot } => Some(slot),
            _ => None,
        })
        .collect();
    eligible.extend((table.stand_ins(&offered).into_iter()).map(|(stand_in, _)| card(stand_in)));
}
