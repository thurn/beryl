//! The navigation-only policy of the autoplayer: a whole game played with `Nav` events and no
//! pointer. Each cycle jumps to a table group, moves right a number of targets, confirms the
//! focused target, and then presses the orange button with `Nav::Primary`. Every other cycle
//! goes to the hand (group 1) and moves a number of cards that grows with every hand cycle, so
//! that each hand card is tried in turn. The cycles between go in turn to the other groups that
//! hold cards or players, so that a creature is declared as an attacker or a blocker, an
//! attacker is aimed at a player or a planeswalker, an ability of a permanent is used, and a
//! card of a prompt's tray is picked up. Piles are left alone, since a confirm on one opens its
//! viewer. While a card is picked up, the plan is one move, in a direction that turns with
//! each card, and a confirm, which drops the card where the move took it. Every few cycles end with
//! `Cancel`, so that a prompt that no confirm answers is closed. It reads the client's focus
//! targets (`Client::focus_targets`), the same list the navigation keys move among, and the
//! role of each target's element in the latest frame, and nothing else.

use std::collections::VecDeque;

use app_client::Client;
use kit_frame::frame::{Role, StateBits};
use kit_probe::agent::{Context, Fault, navigable};
use kit_scene::targets::Group;
use kit_ui::input::Nav;

/// How many cycles pass between two that end with `Nav::Cancel`.
const CANCEL_EVERY: usize = 5;

/// The table group of the viewer's hand.
const HAND: u8 = 1;

/// The plan of the next few navigation events.
#[derive(Default)]
pub(super) struct Navigator {
    cycle: usize,
    queue: VecDeque<Nav>,
    /// How many times a picked-up card has been moved, to turn the direction of the next move.
    carried: usize,
}

impl Navigator {
    /// The next event to give the client, planning a new cycle when the last is done.
    pub(super) fn next(&mut self, client: &Client) -> Nav {
        if held(client) && self.queue.front() != Some(&Nav::Confirm) {
            const MOVES: [Nav; 4] = [Nav::Right, Nav::Down, Nav::Left, Nav::Up];
            self.queue.clear();
            self.queue.push_back(Nav::Confirm);
            self.carried += 1;
            return MOVES[(self.carried - 1) % MOVES.len()];
        }
        if self.queue.is_empty() {
            let (group, moves) = self.aim(client);
            self.queue.push_back(Nav::Group(group));
            self.queue.extend(std::iter::repeat_n(Nav::Right, moves));
            self.queue.push_back(Nav::Confirm);
            self.queue.push_back(Nav::Primary);
            if self.cycle % CANCEL_EVERY == CANCEL_EVERY - 1 {
                self.queue.push_back(Nav::Cancel);
            }
            self.cycle += 1;
        }
        self.queue.pop_front().unwrap_or(Nav::Primary)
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
