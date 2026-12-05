//! The navigation-only policy of the autoplayer: a whole game played with `Nav` events and no
//! pointer. Each cycle jumps to the hand (group 1), moves right a number of cards that grows
//! with every cycle so that each hand card is tried in turn, confirms the focused target, and
//! then presses the orange button with `Nav::Primary`. Every few cycles it ends with `Cancel`,
//! so that a prompt that no confirm answers is closed. It reads the client's focus targets
//! (`Client::focus_targets`), the same list the navigation keys move among, and nothing else.

use std::collections::VecDeque;

use app_client::Client;
use kit_probe::agent::{Context, Fault, navigable};
use kit_scene::targets::Group;
use kit_ui::input::Nav;

/// How many cycles pass between two that end with `Nav::Cancel`.
const CANCEL_EVERY: usize = 5;

/// The plan of the next few navigation events.
#[derive(Default)]
pub(super) struct Navigator {
    cycle: usize,
    queue: VecDeque<Nav>,
}

impl Navigator {
    /// The next event to give the client, planning a new cycle when the last is done.
    pub(super) fn next(&mut self, client: &Client) -> Nav {
        if self.queue.is_empty() {
            let hand = client
                .focus_targets()
                .iter()
                .filter(|target| target.group == Group::Table(1))
                .count();
            self.queue.push_back(Nav::Group(1));
            let moves = self.cycle % hand.max(1);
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
}

/// The reachability check on `frame`: the search over move and group actions must reach every
/// target a pointer can press, and each press point must hit its target.
pub(super) fn reachable(client: &Client, context: &Context) -> Vec<Fault> {
    let targets = client.focus_targets();
    let initial = client.initial_focus_target(&targets);
    navigable::navigable(client.last_frame(), &targets, initial, context)
}
