//! The navigation-only policy of the autoplayer: a whole game played with `Nav` events and no
//! pointer. Each cycle jumps to a table group, moves right a number of targets, confirms the
//! focused target, and then presses the orange button with `Nav::Primary`. Every other cycle
//! goes to the hand (group 1) and moves a number of cards that grows with every hand cycle, so
//! that each hand card is tried in turn. The cycles between go in turn to the other groups that
//! hold cards or players, so that a creature is declared as an attacker or a blocker, an
//! attacker is aimed at a player or a planeswalker, an ability of a permanent is used, and a
//! card of a prompt's tray is picked up. Piles are left alone, since a confirm on one opens its
//! viewer. While a card is picked up, the plan is one move, in a direction that turns with
//! each card, and a confirm, which drops the card where the move took it, and a primary press
//! that submits the prompt once the piles are right. Before each primary press, if the open
//! prompt marks something eligible or lets a player be pressed, focus is moved to it, one step
//! at a time toward where it is drawn, and it is confirmed, since a primary press alone would
//! decline a creature waiting to be aimed. A confirm is left out when focus is not in the group
//! the cycle went to, so that it never presses a control such as undo that the moves overshot
//! into. Every few cycles end with `Cancel` twice (the first leaves a text field, the second
//! closes a sheet or declines the prompt a card opened) and a primary press on what is left. It reads the client's focus
//! targets (`Client::focus_targets`), the same list the navigation keys move among, and the
//! role of each target's element in the latest frame, and nothing else.

use std::collections::VecDeque;

use app_client::Client;
use kit_frame::frame::{ElementId, Place, Role, StateBits};
use kit_probe::agent::{Context, Fault, navigable, pressable};
use kit_scene::targets::Group;
use kit_ui::input::Nav;

/// How many cycles pass between two that end with `Nav::Cancel`.
const CANCEL_EVERY: usize = 5;

/// How many moves a cycle may spend getting focus to the answer of the prompt it goes to.
const SEEK_MOVES: usize = 40;

/// The table group of the viewer's hand.
const HAND: u8 = 1;

/// The plan of the next few navigation events.
#[derive(Default)]
pub(super) struct Navigator {
    cycle: usize,
    queue: VecDeque<Nav>,
    /// How many times a picked-up card has been moved, to turn the direction of the next move.
    carried: usize,
    /// How many times the cycles went to an answer of the prompt, to take each in turn.
    aimed: usize,
    /// Whether the cycle being played has already gone to an answer of the prompt.
    sought: bool,
    /// Whether the confirm that is next is the one that presses the answer of the prompt.
    goal_confirm: bool,
    /// The table group the cycle being played moved to.
    group: u8,
    /// The answer of the prompt that the cycle being played moves focus to, and how many moves
    /// it may still make.
    goal: Option<(ElementId, usize)>,
    /// The element focus was on after the last move toward `goal`, and how many moves in a
    /// row left it there, to try the other axis.
    last: Option<(ElementId, usize)>,
}

impl Navigator {
    /// The next event to give the client, planning a new cycle when the last is done.
    pub(super) fn next(&mut self, client: &Client) -> Nav {
        if held(client) && self.queue.front() != Some(&Nav::Confirm) {
            const MOVES: [Nav; 4] = [Nav::Right, Nav::Down, Nav::Left, Nav::Up];
            self.queue.clear();
            // The primary press after the drop submits a prompt whose piles now hold what it
            // asks for, such as the two cards a look at the top of the library puts in hand.
            self.queue.extend([Nav::Confirm, Nav::Primary]);
            self.carried += 1;
            return MOVES[(self.carried - 1) % MOVES.len()];
        }
        if !held(client)
            && self.goal.is_none()
            && !self.goal_confirm
            && self.queue.front() != Some(&Nav::Confirm)
        {
            let tray = tray_cards(client);
            if let Some(&(card, group)) = tray.get(self.carried % tray.len().max(1)) {
                self.queue.clear();
                self.sought = true;
                self.goal = Some((card, SEEK_MOVES));
                self.goal_confirm = true;
                self.queue.extend([Nav::Confirm, Nav::Primary]);
                if client.focus().and_then(|focus| focus.group) != Some(Group::Table(group)) {
                    return Nav::Group(group);
                }
            }
        }
        if self.queue.front() == Some(&Nav::Primary) && !self.sought {
            // Primary now would decline the creature that awaits its aim, or leave a target
            // unchosen, so one of the prompt's answers is pressed first.
            self.sought = true;
            let answers = answers(client);
            if !answers.is_empty() {
                self.goal = Some((answers[self.aimed % answers.len()], SEEK_MOVES));
                self.aimed += 1;
                self.queue.push_front(Nav::Confirm);
                self.goal_confirm = true;
            }
        }
        if let Some(nav) = self.seek(client) {
            return nav;
        }
        if self.queue.front() == Some(&Nav::Confirm)
            && !self.goal_confirm
            && !held(client)
            && (client.focus().and_then(|focus| focus.group)) != Some(Group::Table(self.group))
        {
            // Moves that overshoot the group, or a jump to a group with no targets, leave
            // focus on a control such as the undo button, which a confirm must not press.
            self.queue.pop_front();
        }
        if self.queue.is_empty() {
            self.sought = false;
            self.goal_confirm = false;
            let (group, moves) = self.aim(client);
            self.group = group;
            self.queue.push_back(Nav::Group(group));
            self.queue.extend(std::iter::repeat_n(Nav::Right, moves));
            self.queue.push_back(Nav::Confirm);
            self.queue.push_back(Nav::Primary);
            if self.cycle % CANCEL_EVERY == CANCEL_EVERY - 1 {
                // The primary press that follows the cancel acts on the closed prompt, so a
                // prompt that offers no primary button, such as the one a hand card opens,
                // cannot keep every primary press from reaching the table.
                // A sheet with a text field open needs two cancels: the first leaves the
                // field, the second closes the sheet.
                self.queue.extend([Nav::Cancel, Nav::Cancel, Nav::Primary]);
            }
            self.cycle += 1;
        }
        self.queue.pop_front().unwrap_or(Nav::Primary)
    }

    /// The move that takes focus a step toward the goal, or `None` when there is no goal, focus
    /// is on it, or the moves for it are spent. Moves go along the axis the goal is farther on,
    /// and along the other one when the last move left focus where it was.
    fn seek(&mut self, client: &Client) -> Option<Nav> {
        let (goal, moves) = self.goal?;
        let targets = client.focus_targets();
        let Some(to) = targets.iter().find(|target| target.id == goal) else {
            self.give_up();
            return None;
        };
        if moves == 0 {
            self.give_up();
            return None;
        }
        let Some(focus) = client.focus() else {
            // Nothing is focused yet, and the first move focuses something.
            self.goal = Some((goal, moves - 1));
            return Some(Nav::Right);
        };
        if focus.id == goal {
            self.goal = None;
            return None;
        }
        let stuck = match self.last {
            Some((id, count)) if id == focus.id => count + 1,
            _ => 0,
        };
        self.last = Some((focus.id, stuck));
        self.goal = Some((goal, moves - 1));
        let (dx, dy) = (to.press.x - focus.press.x, to.press.y - focus.press.y);
        let horizontal = (dx.abs() > dy.abs()) != (stuck % 2 == 1);
        Some(match (horizontal, if horizontal { dx } else { dy } > 0.0) {
            (true, true) => Nav::Right,
            (true, false) => Nav::Left,
            (false, true) => Nav::Down,
            (false, false) => Nav::Up,
        })
    }

    /// Drops the goal and the confirm that would have pressed it, so that a confirm never
    /// presses whatever focus was left on, such as the undo button.
    fn give_up(&mut self) {
        self.goal = None;
        if self.queue.front() == Some(&Nav::Confirm) {
            self.queue.pop_front();
        }
    }

    /// The table group this cycle goes to and how many targets it moves right in it: the hand
    /// every other cycle, and in between each other group of cards or players in turn.
    fn aim(&self, client: &Client) -> (u8, usize) {
        let targets = client.focus_targets();
        let frame = client.last_frame();
        let mut groups: Vec<(u8, usize)> = Vec::new();
        for target in &targets {
            let Group::Table(number) = target.group else {
                continue;
            };
            let role = frame.resolved[target.index as usize].role;
            if !matches!(role, Role::Card | Role::Player) {
                continue;
            }
            match groups.iter_mut().find(|(group, _)| *group == number) {
                Some((_, count)) => *count += 1,
                None => groups.push((number, 1)),
            }
        }
        groups.sort_unstable();
        let turn = self.cycle / 2;
        let others: Vec<(u8, usize)> = (groups.iter().copied())
            .filter(|&(group, _)| group != HAND)
            .collect();
        if self.cycle.is_multiple_of(2) || others.is_empty() {
            let hand = (groups.iter()).find(|&&(group, _)| group == HAND);
            return (HAND, turn % hand.map_or(1, |&(_, count)| count));
        }
        let (group, count) = others[turn % others.len()];
        (group, (turn / others.len()) % count)
    }
}

/// The elements the open prompt takes as answers: what it marks eligible (`StateBits::ELIGIBLE`)
/// and a player it lets be pressed, among the focus targets.
fn answers(client: &Client) -> Vec<ElementId> {
    let frame = client.last_frame();
    let pressable: Vec<u32> = pressable(frame).collect();
    (client.focus_targets().iter())
        .filter(|target| {
            let element = &frame.resolved[target.index as usize];
            element.state.has(StateBits::ELIGIBLE)
                || (element.role == Role::Player && pressable.contains(&target.index))
        })
        .map(|target| target.id)
        .collect()
}

/// The eligible cards in an open prompt tray among the focus targets, with their table group.
fn tray_cards(client: &Client) -> Vec<(ElementId, u8)> {
    let frame = client.last_frame();
    let table = client.table();
    (client.focus_targets().iter())
        .filter_map(|target| {
            let Group::Table(group) = target.group else {
                return None;
            };
            let element = &frame.resolved[target.index as usize];
            (target.place != Place::Layer
                && element.role == Role::Card
                && element.state.has(StateBits::ELIGIBLE)
                && table.in_tray(target.id.0 as usize))
            .then_some((target.id, group))
        })
        .collect()
}

/// Whether a card is drawn as held in the client's latest frame: picked up by Confirm.
pub(super) fn held(client: &Client) -> bool {
    (client.last_frame().resolved.iter()).any(|element| element.state.has(StateBits::HELD))
}

/// The reachability check on `frame`: the search over move and group actions must reach every
/// target a pointer can press, and each press point must hit its target.
pub(super) fn reachable(client: &Client, context: &Context) -> Vec<Fault> {
    let targets = client.focus_targets();
    let initial = client.initial_focus_target(&targets);
    navigable::navigable(client.last_frame(), &targets, initial, context)
}
