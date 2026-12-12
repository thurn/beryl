//! The completer: drives one decision of the viewer's to its end through the UI alone, with the
//! simplest legal answer. It proves that a prompt can be finished by a player, not that the
//! answer is good.
//!
//! It reads the open `DecisionView` from the tick's view and the frame's pressable targets, and
//! picks its next action by the prompt's `ShapeBody`: the orange button (Primary) where the
//! prompt's defaults answer it, eligible cards or players until a pick reaches its minimum,
//! the confirming answer where a pick of the viewer's own object is asked about (whose orange
//! button takes the pick back), cards moved between a split's piles, and the first answer button of a yes-or-no question, a
//! mode or a catalog. With `reorder`, an `Order` prompt, or a split that orders one row of cards
//! on the library (Doomsday's "Order Cards"), first has its first item dragged onto the last. It never presses a target twice, except Primary once per state of the prompt
//! (`PromptView::revision`). When it finds nothing to press for `SOFT_LOCK_TICKS` ticks in a
//! row, `next` gives None. It never presses Concede, Settings, Undo, Cancel or the log. A prompt
//! hidden to show the battlefield (by the random actions taken before the hand-over) is first
//! brought back with its "View Browser" button.
//!
//! `Autoplay::completing` hands a run's decision to a completer, and fails the run when the
//! decision is still open after `COMPLETER_ACTIONS` of its actions.

use game_hud::prompts::ordered_cards;
use glam::Vec2;
use kit_frame::frame::{Frame, Role, StateBits};
use kit_probe::agent::press_point;
use kit_probe::agent::tree::locator_of;
use kit_ui::input::KeyCode;
use vellum_protocol::prompt::{PromptView, ShapeBody, shape_name};
use vellum_protocol::protocol::{DecisionId, DecisionView, PlayerView, Status};

use super::actions::{Action, is_settings, is_undo};
use super::soft_lock::answers;
use super::{SOFT_LOCK, SOFT_LOCK_TICKS, Target, Tick};

/// The most actions other than waits a completer may take before the decision it was handed
/// must have closed.
pub const COMPLETER_ACTIONS: u32 = 40;

/// The names of the containers that the prompt's own controls are drawn in: the prompt bar and
/// its dock, the ways of a mode, the entries of a catalog and its search panel, and the row of
/// an order (`game_hud::prompts`).
const PROMPT_PARTS: [&str; 6] = ["prompt", "dock", "ways", "catalog", "search panel", "order"];

/// Drives one decision to its end through the UI alone, with the simplest legal answer.
pub struct Completer {
    decision: DecisionId,
    reorder: bool,
    /// What was pressed so far (`key`), none of which is pressed again.
    pressed: Vec<String>,
    /// The prompt revision Primary was last pressed on: it is pressed at most once on each.
    primary_on: Option<u32>,
    /// Whether the first item of an order was dragged onto the last.
    dragged: bool,
    /// Whether anything but Primary has been pressed: a yes-or-no question, mode or catalog
    /// then has its first answer, and Primary comes before the other answers.
    answered: bool,
    /// How many ticks in a row it found nothing to press: a prompt's controls fade in after
    /// the table has settled, and take no press until they have.
    idle: u32,
}

/// What the completer can press in a tick.
enum Step {
    Primary,
    /// The prompt's own controls other than Primary: answer buttons, ways, catalog entries.
    Answers,
    /// Cards the prompt marks eligible, or else players a press can choose.
    Eligible,
    /// Any card not yet pressed: a split's cards, which a press moves to the other pile.
    Cards,
    /// Anything that can answer a decision (`soft_lock::answers`).
    Any,
}

impl Completer {
    /// `reorder`: for an `Order` prompt or a split that orders a row on the library, first drag
    /// the first item past the last before Done.
    #[must_use]
    pub fn new(decision: DecisionId, reorder: bool) -> Self {
        Self {
            decision,
            reorder,
            pressed: Vec::new(),
            primary_on: None,
            dragged: false,
            answered: false,
            idle: 0,
        }
    }

    /// The decision this completer finishes.
    #[must_use]
    pub fn decision(&self) -> DecisionId {
        self.decision
    }

    /// The next input toward finishing `decision`, read from the tick's view and pressable
    /// targets. None when it has no move left, which callers count as stuck.
    pub(super) fn next(&mut self, tick: &Tick<'_>) -> Option<Action> {
        let Some(decision) = open(tick.view, self.decision) else {
            return Some(Action::Wait);
        };
        if tick.waiting || !tick.settled {
            return Some(Action::Wait);
        }
        if let Some(show) = (tick.pressable.iter()).find(|target| is_show_prompt(&target.locator)) {
            // The prompt is hidden to show the battlefield, so none of its controls can be
            // pressed until it is brought back, as a player would bring it back.
            self.idle = 0;
            return Some(Action::Press(show.clone()));
        }
        let revision = decision.prompt.revision;
        let steps: &[Step] = match &decision.prompt.body {
            ShapeBody::Candidates => &[Step::Primary, Step::Answers, Step::Eligible, Step::Any],
            ShapeBody::Pick {
                least,
                picked,
                warned,
                ..
            } => {
                if !picked.is_empty() && picked.iter().all(|on| warned.contains(on)) {
                    // The prompt asks whether to aim at the viewer's own object (UI
                    // Conventions, exception 7), and its orange button is the "No" that takes
                    // the pick back. The confirming answer is its other button.
                    &[Step::Answers, Step::Primary]
                } else if picked.len() < usize::from(*least) {
                    &[Step::Eligible, Step::Primary, Step::Answers, Step::Any]
                } else {
                    &[Step::Primary, Step::Eligible, Step::Answers, Step::Any]
                }
            }
            ShapeBody::Order { .. } => {
                if self.reorder
                    && !self.dragged
                    && let Some(drag) = drag_first_onto_last(tick)
                {
                    self.dragged = true;
                    return Some(drag);
                }
                &[Step::Primary, Step::Answers]
            }
            ShapeBody::Split { .. } => {
                if self.reorder
                    && !self.dragged
                    && ordered_cards(&decision.prompt).is_some_and(|row| row.len() >= 2)
                {
                    // The row's cards take a drag only once they have moved into it and are
                    // marked eligible, and Done can be pressed before then, so wait for them.
                    let Some(drag) = drag_first_onto_last(tick) else {
                        self.idle += 1;
                        return (self.idle < SOFT_LOCK_TICKS).then_some(Action::Wait);
                    };
                    self.idle = 0;
                    self.dragged = true;
                    return Some(drag);
                }
                &[Step::Primary, Step::Answers, Step::Cards]
            }
            ShapeBody::Number { .. }
            | ShapeBody::Pay { .. }
            | ShapeBody::Divide { .. }
            | ShapeBody::Declare { .. } => &[Step::Primary, Step::Answers, Step::Eligible],
            ShapeBody::YesNo { .. } | ShapeBody::Mode { .. } | ShapeBody::Catalog { .. } => {
                if self.answered {
                    &[Step::Primary, Step::Answers]
                } else {
                    &[Step::Answers, Step::Primary]
                }
            }
        };
        let Some(target) = steps
            .iter()
            .find_map(|step| self.first(tick, step, revision))
        else {
            self.idle += 1;
            return (self.idle < SOFT_LOCK_TICKS).then_some(Action::Wait);
        };
        self.idle = 0;
        if target.primary {
            self.primary_on = Some(revision);
        } else {
            self.answered = true;
            self.pressed.push(key(&target));
        }
        Some(Action::Press(target))
    }

    /// The first target of `step` that the completer may press on `revision` of the prompt.
    fn first(&self, tick: &Tick<'_>, step: &Step, revision: u32) -> Option<Target> {
        let fresh =
            |target: &&Target| !never(&target.locator) && !self.pressed.contains(&key(target));
        let mut targets = tick.pressable.iter().filter(fresh);
        match step {
            Step::Primary => {
                if self.primary_on == Some(revision) {
                    return None;
                }
                targets.find(|target| target.primary).cloned()
            }
            Step::Answers => targets
                .find(|target| {
                    !target.primary
                        && is_control(target.role)
                        && within_prompt(tick.frame, target.index)
                })
                .cloned(),
            Step::Eligible => targets
                .find(|target| {
                    target.role == Role::Card && has(tick.frame, target.index, StateBits::ELIGIBLE)
                })
                .cloned()
                .or_else(|| {
                    players(tick.frame).find(|target| !self.pressed.contains(&key(target)))
                }),
            Step::Cards => targets.find(|target| target.role == Role::Card).cloned(),
            Step::Any => targets.find(|target| answers(target)).cloned(),
        }
    }
}

/// The open decision `id` in `view`, if the viewer is still deciding it.
pub(super) fn open(view: Option<&PlayerView>, id: DecisionId) -> Option<&DecisionView> {
    match &view?.status {
        Status::Deciding { decision } if decision.id == id => Some(decision),
        _ => None,
    }
}

/// Puts the prompt a click left open into the latest view, as `Sessions::click` does for its
/// own: a click changes the prompt with no new view, so without this a completer would read
/// the prompt as it was before its clicks, and wait for a revision the prompt has passed.
pub(super) fn keep_prompt(latest: Option<&mut PlayerView>, prompt: &PromptView) {
    if let Some(view) = latest
        && let Status::Deciding { decision } = &mut view.status
        && decision.prompt.purpose == prompt.purpose
    {
        decision.prompt.as_mut().clone_from(prompt);
    }
}

/// How a decision is named in a failure: its number, and its prompt's shape and purpose.
fn describe(decision: &DecisionView) -> String {
    let shape = decision
        .prompt
        .body
        .shape()
        .map_or("candidates", shape_name);
    format!(
        "decision {} ({shape}/{})",
        decision.id.seq,
        decision.prompt.purpose.name()
    )
}

/// The failure of a run whose completer could not finish `decision` in `actions` actions,
/// with what the frame offered to press.
fn stuck(decision: &DecisionView, actions: u32, pressable: &[Target]) -> String {
    let mut message = format!(
        "{SOFT_LOCK}: {} is still open after the completer's {actions} actions",
        describe(decision)
    );
    message.push_str("\n  pressable:");
    for target in pressable {
        message.push_str("\n    ");
        message.push_str(&target.locator);
    }
    message
}

/// A drag of the order's first item onto its last, where the order shows two or more: the
/// items of an `Order`'s row, or else the eligible cards, which are a library row's, the
/// leftmost onto the rightmost.
fn drag_first_onto_last(tick: &Tick<'_>) -> Option<Action> {
    let items: Vec<&Target> = (tick.pressable.iter())
        .filter(|target| {
            !target.primary
                && !never(&target.locator)
                && target.role != Role::Button
                && within(tick.frame, target.index, &["order"])
        })
        .collect();
    let items = if items.len() >= 2 {
        items
    } else {
        // A library row's cards, from left to right as the row shows them.
        let mut cards: Vec<&Target> = (tick.pressable.iter())
            .filter(|target| {
                target.role == Role::Card && has(tick.frame, target.index, StateBits::ELIGIBLE)
            })
            .collect();
        cards.sort_by(|a, b| a.at.x.total_cmp(&b.at.x));
        cards
    };
    match items.as_slice() {
        [first, .., last] => Some(Action::Drag((*first).clone(), (*last).clone())),
        _ => None,
    }
}

/// Whether the completer must never press the target this locator names as part of an answer:
/// the settings sheet, Undo, the log, Cancel, and the prompt's button that hides it to show the
/// battlefield and the one that brings it back, which answer nothing. `Completer::next` presses
/// the one that brings it back (`is_show_prompt`) only while the prompt is hidden. Concede and
/// the buttons that leave the game are never pressable to the autoplayer at all.
fn never(locator: &str) -> bool {
    is_settings(locator)
        || is_undo(locator)
        || ["Show log", "Cancel", "View Battlefield", "View Browser"]
            .iter()
            .any(|name| locator.starts_with(&format!("button \"{name}\"")))
}

/// Whether this locator names the button that brings back a prompt hidden to show the
/// battlefield.
fn is_show_prompt(locator: &str) -> bool {
    locator.starts_with("button \"View Browser\"")
}

/// What the completer remembers a pressed target by: a card by its locator, whose number is
/// its object's, and any other control by its role and name, since the HUD gives a control a
/// new number when it draws it again.
fn key(target: &Target) -> String {
    match (target.role, target.locator.rfind(" #")) {
        (Role::Card, _) | (_, None) => target.locator.clone(),
        (_, Some(end)) => target.locator[..end].to_owned(),
    }
}

/// The players a press can choose, as targets: a target or an attack's aim. The player's own
/// element can be drawn under its life orb, where `kit_probe::agent::press_point` finds no
/// point that reaches it, so a press goes to its centre, as a player's would.
fn players(frame: &Frame) -> impl Iterator<Item = Target> + '_ {
    (frame.resolved.iter().enumerate())
        .filter(|(_, element)| element.role == Role::Player && element.interactive)
        .map(|(index, element)| {
            let index = u32::try_from(index).expect("a frame's elements fit a u32");
            let centre = element.corners.iter().copied().sum::<Vec2>() / 4.0;
            Target {
                locator: locator_of(frame, index),
                role: Role::Player,
                primary: false,
                at: press_point(frame, index).unwrap_or(centre),
                index,
            }
        })
}

/// Whether a role is one a prompt answers with: not a toggle, a text field or a slider.
fn is_control(role: Role) -> bool {
    !matches!(role, Role::Toggle | Role::Field | Role::Slider)
}

/// Whether the element at `index` has `bits` set.
fn has(frame: &Frame, index: u32, bits: u32) -> bool {
    (frame.resolved.get(index as usize)).is_some_and(|element| element.state.has(bits))
}

/// Whether the element at `index` is drawn inside one of the prompt's own containers.
fn within_prompt(frame: &Frame, index: u32) -> bool {
    within(frame, index, &PROMPT_PARTS)
}

/// Whether the settings sheet, the game log or a pile viewer (the overlay that lists a
/// library or graveyard) covers the prompt: one of the frame's pressable targets is drawn
/// inside the sheet or viewer, or the log's hide button is pressable. A completer can press
/// nothing of the prompt's until the overlay is closed.
pub(super) fn covered(tick: &Tick<'_>) -> bool {
    (tick.pressable.iter()).any(|target| {
        target.locator.starts_with("button \"Hide log\"")
            || within(tick.frame, target.index, &["settings", "viewer"])
    })
}

/// Whether the element at `index` has an ancestor named one of `names`.
fn within(frame: &Frame, index: u32, names: &[&str]) -> bool {
    let mut at = frame
        .resolved
        .get(index as usize)
        .map(|element| element.parent);
    while let Some(parent) = at.and_then(|parent| frame.resolved.get(parent as usize)) {
        if names.contains(&frame.name(parent.name)) {
            return true;
        }
        at = Some(parent.parent);
    }
    false
}

/// Picks the decision a run hands to a completer (`Autoplay::completing`): asked about each
/// decision the viewer is deciding until it gives `Some(reorder)`, which hands that decision to
/// `Completer::new(id, reorder)`.
pub type Hands = Box<dyn FnMut(&DecisionView) -> Option<bool>>;

/// A decision a completer finished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completed {
    /// The decision's number, and its prompt's shape and purpose, as `decision 12 (pick/discard)`.
    pub decision: String,
    /// The completer's actions other than waits.
    pub actions: u32,
}

/// Keeps `handing` up to date at the start of a tick: the decision it holds, once it has
/// closed and no click awaits its reply (`replied`), is given as finished; with none held, the
/// open decision in `view` is handed over if `hands` picks it.
pub(super) fn hand_over(
    handing: &mut Option<Handing>,
    hands: &mut Option<Hands>,
    replied: bool,
    view: Option<&PlayerView>,
) -> Option<Completed> {
    match (handing.as_ref(), hands.as_mut()) {
        (Some(handed), _) => replied.then(|| handed.completed(view)).flatten(),
        (None, Some(hands)) => {
            *handing = Handing::of(hands, view);
            None
        }
        (None, None) => None,
    }
}

/// A decision handed to a completer, and the actions the completer took on it.
pub(super) struct Handing {
    completer: Completer,
    described: String,
    actions: u32,
    /// How many times it closed an overlay that covered the prompt, and the tick of the last.
    closed: u32,
    closed_at: Option<u32>,
}

/// How many times a completer may close the sheet or log that covers its prompt, and how many
/// ticks it gives each to leave before it tries again.
const CLOSES: u32 = 5;
const CLOSE_WAIT: u32 = 60;

impl Handing {
    /// Hands `decision` to a completer, without reordering: the decision has stayed open
    /// through `HAND_OVER_ACTIONS` random actions (`Progress`).
    pub(super) fn taking(decision: &DecisionView) -> Self {
        Self {
            completer: Completer::new(decision.id, false),
            described: describe(decision),
            actions: 0,
            closed: 0,
            closed_at: None,
        }
    }

    /// Hands `decision` to a completer if `hands` picks it.
    fn of(hands: &mut Hands, view: Option<&PlayerView>) -> Option<Self> {
        let Status::Deciding { decision } = &view?.status else {
            return None;
        };
        let reorder = hands(decision)?;
        Some(Self {
            completer: Completer::new(decision.id, reorder),
            described: describe(decision),
            actions: 0,
            closed: 0,
            closed_at: None,
        })
    }

    /// The finished decision, once `view` no longer shows it open.
    fn completed(&self, view: Option<&PlayerView>) -> Option<Completed> {
        open(view, self.completer.decision())
            .is_none()
            .then(|| Completed {
                decision: self.described.clone(),
                actions: self.actions,
            })
    }

    /// The completer's next action, or why the run fails: it had no move left, or the decision
    /// is still open after `COMPLETER_ACTIONS` of its actions.
    pub(super) fn act(&mut self, tick: &Tick<'_>) -> Result<Action, String> {
        let Some(decision) = open(tick.view, self.completer.decision()) else {
            return Ok(Action::Wait);
        };
        if covered(tick) && self.closed < CLOSES {
            // A sheet, the log or a pile viewer covers the prompt, as when the random policy's
            // last click or key opened it: close it as a player does (the log's hide button,
            // the viewer's close button, else Escape), which takes no part of the decision's
            // actions.
            if self
                .closed_at
                .is_none_or(|at| tick.number >= at + CLOSE_WAIT)
            {
                self.closed += 1;
                self.closed_at = Some(tick.number);
                let hide = tick.pressable.iter().find(|t| {
                    t.locator.starts_with("button \"Hide log\"")
                        || (t.locator.starts_with("button \"close\"")
                            && within(tick.frame, t.index, &["viewer"]))
                });
                return Ok(hide.map_or(Action::Key(KeyCode::Escape), |t| Action::Press(t.clone())));
            }
            return Ok(Action::Wait);
        }
        if self.actions >= COMPLETER_ACTIONS {
            return Err(stuck(decision, self.actions, tick.pressable));
        }
        let action = (self.completer.next(tick))
            .ok_or_else(|| stuck(decision, self.actions, tick.pressable))?;
        if action != Action::Wait {
            self.actions += 1;
        }
        Ok(action)
    }
}
