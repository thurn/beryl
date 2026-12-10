//! What a generated scenario does: its openings, and each run of one played to a quiet
//! position through [`Live`].

use std::collections::BTreeSet;

use vellum_engine::card::{
    Ability, AbilityKind, CardDef, FaceIx, ObjectAbility, TargetKind, TriggerEvent, Types,
};

use vellum_card::{Kinds, Players, Seat, Term};
use vellum_engine::{CardTable, Decision, DecisionKind, Opt, Outcome, Step, TurnStep, Zone};
use vellum_scenario::{Action, Assertion, Ending, Live, P0, Pick, Scenario};

use super::position::{LAST_TURN, Place, TURN};
use super::recipe::next_delayed_step;
use super::touch;
use crate::generate::unambiguous;
use crate::props;

/// The most actions one run takes before it is cut off, a bound no card reaches today.
const MOST_ACTIONS: usize = 80;

/// A delay created on the last regular turn can wait for the same player's next turn.
const LAST_DELAYED_TURN: u16 = LAST_TURN + 2;

/// Answers given, each as a question (its kind and the actions that answer it) and the index
/// of the answer.
pub(super) type Answers = BTreeSet<(String, usize)>;

/// One thing a run does when no question is open.
#[derive(Clone, Copy, Debug)]
pub(super) enum Stimulus {
    /// An action taken at its owner's priority with the stack empty.
    Act(Action),
    /// An action player 0 takes at their priority with something on the stack: a response.
    Respond(Action),
    /// Take this action if the preceding play left it legal. Otherwise drop this run.
    Try(Action),
    /// Try an action at the given player's priority with something on the stack.
    TryRespond(Seat, Action),
    /// Cast a card only once an earlier action gave it permission in this zone.
    CastFrom(Seat, &'static str, Zone),
    /// Choose this target if the runner has not already chosen its sole target.
    Aim(Action),
    /// Pass priority, the stack empty, until the game reaches step `.1` of turn `.0`. Unlike
    /// [`Action::AdvanceTo`], it lets every question on the way be asked: an attacker to
    /// declare, a trigger's target.
    PassUntil(u16, TurnStep),
    /// Pass any earlier priority in this step so this player can act.
    PassPriorityTo(Seat),
    /// Stop here, whatever is on the stack.
    Hold,
    /// Keep this run even if the source acted through a rule or replacement.
    Keep,
}

/// One run of an opening.
#[derive(Clone)]
pub(super) struct Run {
    pub(super) actions: Vec<Action>,
    /// Whether the card did anything: it was played or activated, something of its or its
    /// tokens' went on the stack, or it produced mana as a source for a spell.
    pub(super) touched: bool,
    /// Whether a question followed an order of triggers that had the same source name and
    /// ability identity, so an oracle might put a different copy on top.
    pub(super) unordered: bool,
    /// A recipe could not take its prescribed action in this branch.
    pub(super) unavailable: bool,
}

/// The cards player 0 casts a spell of the card's own in response to: a sorcery, and a
/// creature spell, which some counters want.
const LEADS: [&str; 2] = [props::SORCERY.card, props::VANILLA.card];

/// The sorcery lead with its target chosen, the opponent's untapped creature: for a
/// card that can respond only to an instant or sorcery spell, as Fork copies one, which the
/// leads above never let respond, since the sorcery's target is still to choose when player 0
/// would.
const TARGETED_LEAD: &[Action] = &[
    Action::cast(P0, props::SORCERY.card),
    Action::choose(P0, DecisionKind::Target, props::FLIER.card),
];

/// The ability player 0 activates for a card that targets an ability on the stack to respond
/// to: the equip ability of the Equipment the witness for such cards puts on the battlefield
/// beside one creature of player 0's, its one target, which the runner chooses unasked
/// ([`super::witness`]).
const ABILITY_LEAD: Action = Action::activate(P0, props::EQUIPMENT.card, 1);

/// The spells and abilities player 0 puts on the stack for the card to respond to, each named
/// for a label, after none at all: [`LEADS`] but the card itself, and for a card that targets
/// abilities, an equip ability. None for a card as mana.
fn leads(
    def: &'static CardDef,
    place: Place,
    targets_abilities: bool,
) -> Vec<Option<(&'static str, Vec<Action>)>> {
    let mut leads = vec![None];
    if !matches!(place, Place::Mana(..)) {
        leads.extend(
            LEADS
                .iter()
                .filter(|&&lead| lead != def.name)
                .map(|&l| Some((l, vec![Action::cast(P0, l)]))),
        );
        if targets_abilities {
            leads.push(Some(("an equip ability", vec![ABILITY_LEAD])));
        }
    }
    leads
}

/// Keeps the end-step opening for triggers that can fire after the main-phase play. An Aura
/// watching its enchanted player or an ability tied to an extra turn may need the next turn.
/// The walk follows delays still pending after these steps. A card that keeps permanents from
/// untapping waits for the opponent's next upkeep, past the untap step it skips.
fn wait_for_step_trigger(def: &CardDef, place: Place) -> Option<Stimulus> {
    let skips = super::witness::skips_untap(def).then_some((LAST_TURN, TurnStep::Upkeep));
    def.faces
        .iter()
        .flat_map(|face| face.abilities)
        .filter_map(Ability::trigger)
        .filter(|t| match t.event {
            TriggerEvent::Step(step) | TriggerEvent::FirstStep(step) => {
                !t.delayed || t.exact_turn || !t.next_turn && step > TurnStep::PrecombatMain
            }
            TriggerEvent::MainPhase => true,
            _ => false,
        })
        .map(|trigger| {
            let late = trigger.exact_turn || trigger.whose == Players::Enchanted;
            (if late { LAST_TURN } else { TURN }, TurnStep::End)
        })
        .chain(skips)
        .max()
        .filter(|_| !matches!(place, Place::Mana(..)))
        .map(|(turn, step)| Stimulus::PassUntil(turn, step))
}

/// Every opening of a scenario of `def` starting in `place`, labelled: each action naming the
/// card its owner can take at the first priority in their main phase, each they can take in
/// response to a spell of theirs that they could not take there, and each event a triggered
/// ability of the card's waits for that the position can bring about. As mana, each spell
/// its owner can cast.
pub(super) fn openings(
    cards: &'static CardTable,
    def: &'static CardDef,
    place: Place,
    start: &Scenario,
    prelude: &[Action],
    preamble: &[Stimulus],
) -> Vec<(String, Vec<Stimulus>)> {
    let with = |more: &[Stimulus]| preamble.iter().chain(more).copied().collect::<Vec<_>>();
    let wait = wait_for_step_trigger(def, place);
    let then = wait.as_slice();
    // A card that targets a spell, with its spell ability or as it enters, responds to each
    // lead even where it can be cast without.
    let targets = |kind: fn(TargetKind) -> bool| {
        (def.faces.iter().flat_map(|face| face.abilities))
            .any(|a| a.targets().iter().any(|t| kind(t.kind)))
    };
    let targets_spells =
        targets(|kind| matches!(kind, TargetKind::Spell | TargetKind::SpellOrPermanent));
    let targets_abilities = targets(|kind| kind.abilities().is_some());
    let mut out: Vec<(String, Vec<Stimulus>)> = Vec::new();
    let top = super::witness::library_top(def, start);
    let mut leads = leads(def, place, targets_abilities);
    let mut i = 0;
    let mut targeted = false;
    while i < leads.len() {
        let lead = leads[i].clone();
        i += 1;
        let responded = out
            .iter()
            .any(|(label, _)| label.contains(" in response to "));
        if i == leads.len() && targets_spells && !responded && !targeted && i > 1 {
            targeted = true;
            leads.push(Some((props::SORCERY.card, TARGETED_LEAD.to_vec())));
        }
        let cast = lead.as_ref().map(|(_, actions)| actions.as_slice());
        let mut to: Vec<Stimulus> = cast
            .unwrap_or_default()
            .iter()
            .map(|&a| Stimulus::Act(a))
            .collect();
        to.push(Stimulus::Hold);
        let ran = Walk::new(cards, start, prelude).and_then(|w| {
            walk(
                def,
                &with(&to),
                w,
                None,
                &mut Answers::new(),
                &mut Vec::new(),
            )
        });
        let Ok(Walk { mut live, .. }) = ran else {
            continue;
        };
        let Ok(Step::Decide(d)) = live.position(Action::pass(P0)) else {
            continue;
        };
        if d.kind != DecisionKind::Priority || d.player != P0 {
            continue;
        }
        for action in unambiguous(&live, &d, false) {
            let label = match place {
                Place::Mana(..) => match action {
                    Action::Cast { card, .. } if !is(def, card) => format!("cast {card}"),
                    _ => continue,
                },
                _ => match label(action, def, top) {
                    Some(label) => label,
                    None => continue,
                },
            };
            match cast {
                None => out.push((label, with(&[&[Stimulus::Act(action)], then].concat()))),
                Some(cast)
                    if targets_spells
                        || targets_abilities
                        || !out.iter().any(|(l, _)| *l == label) =>
                {
                    let lead = lead.as_ref().map(|&(name, _)| name).unwrap_or_default();
                    let mut stimuli: Vec<Stimulus> =
                        cast.iter().map(|&a| Stimulus::Act(a)).collect();
                    stimuli.push(Stimulus::Respond(action));
                    stimuli.extend_from_slice(then);
                    out.push((format!("{label} in response to {lead}"), with(&stimuli)));
                }
                Some(_) => {}
            }
        }
    }
    if let Place::Battlefield(f) = place {
        out.extend(
            mana_taps(def, f)
                .into_iter()
                .map(|(label, stimuli)| (label, with(&stimuli))),
        );
        out.extend(
            awaited(def, f)
                .into_iter()
                .map(|(label, stimuli)| (label, with(&stimuli))),
        );
    }
    out
}

/// Activate each ability of face `f` that produces one kind of mana on its own, including
/// abilities whose amount counts objects on the battlefield. The snapshot shows the mana
/// pool, where the oracles can compare the kind and amount before it is spent.
fn mana_taps(def: &'static CardDef, f: FaceIx) -> Vec<(String, Vec<Stimulus>)> {
    def.face(f)
        .abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            a.kind() == AbilityKind::Mana
                && matches!(
                    a.product(),
                    [Term { kinds: Kinds::Fixed(colors), .. }] if colors.is_power_of_two()
                )
        })
        .map(|(i, _)| {
            let index = u8::try_from(i).expect("a face has fewer than 256 abilities");
            let action = Action::activate(P0, def.name, index);
            (
                format!("tap ability {i} for mana"),
                vec![Stimulus::Try(action)],
            )
        })
        .collect()
}

/// The battlefield openings for events this face's triggered abilities wait for.
fn awaited(def: &'static CardDef, f: FaceIx) -> Vec<(String, Vec<Stimulus>)> {
    let face = def.face(f);
    let mut events: Vec<TriggerEvent> = face
        .abilities
        .iter()
        .filter_map(Ability::trigger)
        .filter(|t| !t.delayed)
        .map(|t| t.event)
        .collect();
    events.dedup_by(|a, b| format!("{a:?}") == format!("{b:?}"));
    let mut out = Vec::new();
    let attacks = events.iter().any(|e| {
        matches!(
            e,
            TriggerEvent::Attacks
                | TriggerEvent::PlayerAttacks
                | TriggerEvent::DealsDamage
                | TriggerEvent::DealsCombatDamageToPlayer(_)
                | TriggerEvent::IsDealtDamage { .. }
                | TriggerEvent::Dies
                | TriggerEvent::Leaves
        )
    });
    if attacks && face.types.contains(Types::CREATURE) {
        let combat = vec![Stimulus::PassUntil(TURN, TurnStep::EndOfCombat)];
        out.push(("attack".to_owned(), combat));
    }
    for event in &events {
        match *event {
            TriggerEvent::Step(step) | TriggerEvent::FirstStep(step) => {
                for turn in [TURN, LAST_TURN] {
                    // The preamble plays this turn's beginning phase.
                    if turn > TURN || (step as u8) > TurnStep::PrecombatMain as u8 {
                        let until = Stimulus::PassUntil(turn, step);
                        out.push((format!("to {step:?} of turn {turn}"), vec![until]));
                    }
                }
            }
            TriggerEvent::Casts | TriggerEvent::CastsFrom(Zone::Hand) => {
                let cast = Stimulus::Act(Action::cast(P0, props::SORCERY.card));
                out.push(("cast a sorcery".to_owned(), vec![cast]));
            }
            _ => {}
        }
    }
    out
}

/// A run in progress: the game, what it did so far, and the index of the stimulus it is on.
/// A copy goes on from the same position, as a run that answers a question otherwise does.
#[derive(Clone)]
pub(super) struct Walk {
    live: Live,
    run: Run,
    next: usize,
    last_turn: u16,
    // Choosing a trigger can change which effect asks the next question. Explore
    // the answers separately for each distinct order.
    trigger_order: Vec<(&'static str, u8)>,
}

impl Walk {
    /// A walk from `start`, with player 0 having taken the actions of `prelude`: a witness's
    /// (`super::witness`), each question in it answered.
    pub(super) fn new(
        cards: &'static CardTable,
        start: &Scenario,
        prelude: &[Action],
    ) -> Result<Walk, String> {
        let mut live = Live::new(cards, start).map_err(|f| f.message)?;
        for &action in prelude {
            live.act(action)
                .map_err(|e| format!("the witness's prelude: {e}"))?;
        }
        Ok(Walk {
            live,
            run: Run {
                actions: prelude.to_vec(),
                touched: false,
                unordered: false,
                unavailable: false,
            },
            next: 0,
            last_turn: LAST_TURN,
            trigger_order: Vec::new(),
        })
    }

    /// Carry out an action prescribed by a recipe when it applies to this decision.
    fn try_stimulus(&mut self, pending: Option<Stimulus>, decision: &Decision) -> bool {
        let at_priority =
            decision.kind == DecisionKind::Priority && self.live.state().stack().is_empty();
        let action = match pending {
            Some(Stimulus::Aim(answer)) => {
                if let Action::Answer { player, kind, .. } = answer
                    && (kind != decision.kind || player != decision.decider)
                {
                    // The runner chooses a sole legal target silently.
                    self.next += 1;
                    return true;
                }
                Some(answer)
            }
            Some(Stimulus::Try(action)) if at_priority => Some(action),
            Some(Stimulus::TryRespond(player, action))
                if decision.kind == DecisionKind::Priority =>
            {
                if self.live.state().stack().is_empty() {
                    None
                } else if decision.player == player {
                    Some(action)
                } else {
                    return false;
                }
            }
            Some(Stimulus::CastFrom(player, card, zone)) if at_priority => self
                .live
                .picks(decision)
                .into_iter()
                .find_map(|(choice, action)| {
                    let Opt::Cast { slot, .. } = decision.candidates.option(choice)? else {
                        return None;
                    };
                    (decision.player == player
                        && self.live.name(slot) == card
                        && self.live.state().object(slot).zone() == zone)
                        .then_some(action)
                }),
            _ => return false,
        };
        // A recipe need not remain legal after each alternate branch. Only the action
        // under the current decision is optional. Errors advancing the game still fail it.
        if let Some(action) = action
            && self.live.act(action).is_ok()
        {
            self.run.actions.push(action);
            self.run.touched = true;
            self.next += 1;
        } else {
            self.run.unavailable = true;
        }
        true
    }

    /// The run, done: a script that ends the game says so, or the runner, which plays no
    /// further than its last action asks, would stop before the end. In a mana opening, keep
    /// the run when the card produced mana, even if its activation cost removed it.
    pub(super) fn finish(self, def: &'static CardDef, place: Place) -> Run {
        let Walk { live, mut run, .. } = self;
        let s = live.state();
        let ending = match s.outcome() {
            Some(Outcome::Win(player)) => Some(Ending::Win { player }),
            Some(Outcome::Draw) => Some(Ending::Draw),
            _ => None,
        };
        let outcome = ending.map(|outcome| Action::assert(Assertion::Outcome { outcome }));
        run.actions.extend(outcome);
        if let Place::Mana(face, _) = place {
            run.touched = live.made_mana(def.face(face).name) || live.made_mana(def.name);
        }
        run
    }
}

/// `walk` played on through `stimuli` to a quiet position: the stack resolved and every
/// question answered. The first question takes answer `first` where it is given; each other
/// takes its first answer, and each of its other answers not yet in `taken` joins `taken`
/// and goes to `branches` with a copy of the walk at that question, for a later run.
#[allow(clippy::too_many_lines)]
pub(super) fn walk(
    def: &'static CardDef,
    stimuli: &[Stimulus],
    mut walk: Walk,
    mut first: Option<usize>,
    taken: &mut Answers,
    branches: &mut Vec<(Walk, usize)>,
) -> Result<Walk, String> {
    let ours = |live: &Live| touch::ours(live, def);
    let mut ordered_by_name = false;
    for _ in 0..MOST_ACTIONS {
        let s = walk.live.state();
        if s.outcome().is_some() || s.turn().number() > walk.last_turn {
            break;
        }
        let pending = stimuli.get(walk.next).copied();
        if matches!(pending, Some(Stimulus::Keep)) {
            walk.run.touched = true;
            walk.next += 1;
            continue;
        }
        let probe = match (s.stack().is_empty(), pending) {
            (_, Some(Stimulus::Hold)) => break,
            // Done, unless what was done triggered something not yet on the stack.
            (
                true,
                None
                | Some(
                    Stimulus::PassUntil(..)
                    | Stimulus::PassPriorityTo(_)
                    | Stimulus::Keep
                    | Stimulus::CastFrom(..),
                ),
            ) => Action::pass(P0),
            (true, Some(Stimulus::Act(action) | Stimulus::Try(action) | Stimulus::Aim(action)))
            | (_, Some(Stimulus::TryRespond(_, action)))
            | (false, Some(Stimulus::Respond(action))) => action,
            (true, Some(Stimulus::Respond(_))) => {
                return Err("nothing on the stack to respond to".to_owned());
            }
            (false, _) => Action::Resolve,
        };
        let Step::Decide(d) = walk.live.position(probe)? else {
            break;
        };
        walk.run.touched |= ours(&walk.live);
        let now = *walk.live.state().turn();
        if now.number() > walk.last_turn {
            break;
        }
        if walk.try_stimulus(pending, &d) {
            if walk.run.unavailable {
                break;
            }
            continue;
        }
        let action = if d.kind == DecisionKind::Priority {
            let stack = !walk.live.state().stack().is_empty();
            // Only follow a delay once the opening's actions and their effects have finished.
            // This lets the same opening stop earlier on a branch that created no delay.
            let delayed = if pending.is_none() && !stack {
                next_delayed_step(&walk.live, def).filter(|&(turn, _)| turn <= LAST_DELAYED_TURN)
            } else {
                None
            };
            let pending = pending.or(delayed.map(|(turn, step)| Stimulus::PassUntil(turn, step)));
            // The action to take, and whether it carries out the pending stimulus.
            let (action, done) = match pending {
                Some(Stimulus::Respond(action)) if stack && d.player == P0 => (action, true),
                Some(Stimulus::TryRespond(..)) => (Action::pass(d.decider), false),
                _ if stack => (Action::Resolve, false),
                Some(Stimulus::Act(action)) => (action, true),
                Some(Stimulus::PassPriorityTo(player)) => {
                    if d.player == player {
                        walk.next += 1;
                        continue;
                    }
                    (Action::pass(d.decider), false)
                }
                Some(Stimulus::PassUntil(turn, step)) => {
                    let later = (now.number(), now.step()) < (turn, step);
                    if !later && delayed.is_none() {
                        walk.next += 1;
                        continue;
                    }
                    walk.last_turn = walk.last_turn.max(turn);
                    // Straight there where nobody is asked anything on the way, which a copy
                    // of the game finds out; else one pass at a time.
                    let advance = Action::AdvanceTo { turn, step };
                    let mut trial = walk.live.clone();
                    if later && trial.act(advance).is_ok() && trial.state().outcome().is_none() {
                        walk.live = trial;
                        walk.run.actions.push(advance);
                        if delayed.is_none() {
                            walk.next += 1;
                        }
                        continue;
                    }
                    let pass = Action::pass(d.decider);
                    // The resolution probe can finish a paused effect and stop at an
                    // otherwise silent priority. A scripted pass would not set that breakpoint.
                    if matches!(probe, Action::Resolve)
                        && d.len() == 1
                        && walk.live.state().profile().full_control != Some(d.player)
                    {
                        walk.live.act(pass)?;
                        continue;
                    }
                    (pass, false)
                }
                Some(
                    Stimulus::Respond(_)
                    | Stimulus::Hold
                    | Stimulus::Keep
                    | Stimulus::Aim(_)
                    | Stimulus::Try(_)
                    | Stimulus::CastFrom(..),
                )
                | None => break,
            };
            if done {
                walk.run.touched |= names_card(action, def);
                walk.next += 1;
            }
            action
        } else if let Some(Stimulus::Act(answer @ Action::Answer { kind, .. })) = pending
            && kind == d.kind
        {
            // A lead's own answer, as its sorcery's target.
            walk.next += 1;
            answer
        } else {
            let mut picks = unambiguous(&walk.live, &d, true);
            if picks.is_empty() && d.kind == DecisionKind::TriggerOrder {
                // Copies of the same named trigger may still be indistinguishable.
                picks.extend(walk.live.picks(&d).first().map(|&(_, action)| action));
                ordered_by_name = true;
            } else if ordered_by_name {
                walk.run.unordered = true;
            }
            if picks.is_empty() {
                return Err(format!("no scripted answer to a {:?} decision", d.kind));
            }
            let question = format!(
                "{:?} {:?} {:?} {picks:?}",
                walk.trigger_order,
                d.kind,
                d.prompt.counter_cost(),
            );
            let answer = first.take().unwrap_or_else(|| {
                for other in 1..picks.len() {
                    if taken.insert((question.clone(), other)) {
                        branches.push((walk.clone(), other));
                    }
                }
                taken.insert((question, 0));
                0
            });
            *picks
                .get(answer)
                .ok_or_else(|| format!("no answer {answer} to a {:?} decision", d.kind))?
        };
        if let Action::Answer {
            pick: Pick::Trigger { card, ability },
            ..
        } = action
        {
            walk.trigger_order.push((card, ability));
        }
        if act(&mut walk.live, &mut walk.run.actions, action)? {
            break;
        }
    }
    Ok(walk)
}

/// Runs `action`, adding it to `actions`, and whether the game is over after it: an action that ends the game ends
/// the run, and is no failure.
fn act(live: &mut Live, actions: &mut Vec<Action>, action: Action) -> Result<bool, String> {
    match live.act(action) {
        Ok(()) => {}
        Err(_) if live.state().outcome().is_some() => {}
        Err(e) => return Err(e),
    }
    actions.push(action);
    Ok(live.state().outcome().is_some())
}

/// Whether `action` plays the card named `card` or activates one of its abilities, which may
/// put nothing on the stack: a land, or a mana ability.
fn names_card(action: Action, def: &CardDef) -> bool {
    match action {
        Action::PlayLand { card, .. }
        | Action::Cast { card, .. }
        | Action::Activate { card, .. }
        | Action::TurnFaceUp { card, .. } => is(def, card),
        _ => false,
    }
}

/// Whether `name` is `def`'s name or a face's, which a transformed permanent is known by
/// (CR 712.6d).
fn is(def: &CardDef, name: &str) -> bool {
    name == def.name || def.faces.iter().any(|face| face.name == name)
}

/// How an opening's action naming the card `card` is labelled, or `None` for one that names
/// another card.
/// The label of an opening that takes `action` on `def` or on the library's `top` card.
fn label(action: Action, def: &CardDef, top: Option<&str>) -> Option<String> {
    let card = |c: &str| is(def, c);
    let label = match action {
        Action::PlayLand { card: c, .. } | Action::Cast { card: c, .. } if top == Some(c) => {
            format!("play {c} from the top of the library")
        }
        Action::PlayLand { card: c, .. } if card(c) => "play".to_owned(),
        Action::Cast {
            card: c,
            face,
            costs,
            ..
        } if card(c) => {
            if face == FaceIx::FUSED {
                return Some("cast fused".to_owned());
            }
            let face = if face == FaceIx::FRONT {
                String::new()
            } else {
                " back face".to_owned()
            };
            let costs = if costs.is_empty() {
                String::new()
            } else {
                format!(" with options {:b}", costs.bits())
            };
            format!("cast{face}{costs}")
        }
        Action::Activate {
            card: c, ability, ..
        } if card(c) => match ability {
            ObjectAbility::Own(i) => format!("activate ability {}", i.index()),
            ObjectAbility::Granted(k) => format!("activate granted ability {k}"),
            ObjectAbility::Merged(place, i) => {
                format!("activate ability {} of merged card {place}", i.index())
            }
            ObjectAbility::Lent(row, k) => format!("activate lent ability {k} of row {row}"),
        },
        Action::TurnFaceUp { card: c, .. } if card(c) => "turn face up".to_owned(),
        _ => return None,
    };
    Some(label)
}

#[cfg(test)]
mod tests {
    use vellum_card::prelude::*;
    use vellum_engine::{CardTable, DecisionKind};
    use vellum_scenario::{Action, Live, P0, P1, Pick, Scenario, prelude::ME};

    use super::{Answers, Run, Stimulus, TURN, Walk, props, walk};
    use crate::CARDS;

    const ATTACKER_NAME: &str = "Graveyard Attacker";
    static ATTACKER: CardDef = Face::EMPTY
        .named(ATTACKER_NAME)
        .types(Types::CREATURE)
        .power_toughness(5, 5)
        .abilities(&[whenever_attacks(&sequence(&[
            may_choose(
                you(),
                cards_in(
                    Zone::Graveyard,
                    &Players::You,
                    Filter::Types(Types::CREATURE),
                ),
                Prompt::new(Purpose::Choose).most(1),
            ),
            return_to_hand(those()),
        ]))])
        .card();

    #[test]
    fn generated_combat_replays_opponent_priority_after_a_forced_pick() {
        const CREATURE: &str = props::VANILLA.card;
        const LAND: &str = props::NONBASIC_LAND.card;
        static TEST_CARDS: &[&CardDef] = &[&ATTACKER];
        let cards = Box::leak(Box::new(CardTable::overriding(&CARDS, TEST_CARDS)));
        let scenario = Scenario::new("An attack trigger returns a creature before blockers")
            .at(TURN, P0, TurnStep::BeginningOfCombat)
            .battlefield(P0, &[ATTACKER_NAME])
            .graveyard(P0, &[CREATURE])
            .battlefield(P1, &[CREATURE, LAND, LAND, LAND])
            .hand(P1, &[props::REMOVAL.card]);
        let mut live = Live::new(cards, &scenario).unwrap();
        for action in [
            Action::pass(P1),
            ME.attacks_with(ATTACKER.name),
            Action::Resolve,
            ME.yes(),
        ] {
            live.act(action).unwrap();
        }
        let prefix = live.actions().len();
        let from = Walk {
            run: Run {
                actions: live.actions().to_vec(),
                touched: true,
                unordered: false,
                unavailable: false,
            },
            live,
            next: 0,
            last_turn: super::LAST_TURN,
            trigger_order: Vec::new(),
        };
        let mut actions = walk(
            &ATTACKER,
            &[Stimulus::PassUntil(TURN, TurnStep::EndOfCombat)],
            from,
            None,
            &mut Answers::new(),
            &mut Vec::new(),
        )
        .unwrap()
        .run
        .actions;
        actions.push(ME.has(Zone::Hand, CREATURE, 1));
        let actions = actions.leak();
        vellum_scenario::run(cards, &scenario.actions(actions)).unwrap();
        assert!(
            matches!(
                actions[prefix..],
                [
                    Action::Answer {
                        player: P1,
                        kind: DecisionKind::Priority,
                        pick: Pick::Pass
                    },
                    Action::Answer {
                        player: P1,
                        kind: DecisionKind::Blocker,
                        ..
                    },
                    ..
                ]
            ),
            "{actions:?}"
        );
    }
}
