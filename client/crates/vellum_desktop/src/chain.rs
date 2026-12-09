//! A scripted run of successive swaps for the swap measurement (`test-hooks` builds only): the
//! host asks for the next swap only after the previous one has finished its trial, and can read
//! the process's resident memory after the first and the last swap.

use std::collections::VecDeque;

use crate::client::Client;
use crate::events::Event;
use crate::ffi::{VELLUM_PHASE_MOVE, VELLUM_POINTER_MOUSE, VellumPointer};
use crate::memory;
use crate::swap::{Kind, Swapper};

pub struct Chain {
    queue: VecDeque<String>,
    /// The commit asked for and not yet completed.
    in_flight: Option<String>,
    completed: u32,
    measure: bool,
    /// Pointer moves sent so far.
    moves: u32,
}

impl Chain {
    pub fn new(commits: Vec<String>, measure: bool) -> Chain {
        Chain {
            queue: commits.into(),
            in_flight: None,
            completed: 0,
            measure,
            moves: 0,
        }
    }

    /// Whether a swap is still to be asked for or to finish its trial, so the run must go on.
    pub fn busy(&self) -> bool {
        self.in_flight.is_some() || !self.queue.is_empty()
    }

    /// Moves the pointer a little. An idle start screen stops drawing after its first moments,
    /// and a trial needs ten seconds of drawn frames, which a window has because its pointer
    /// and the system keep moving. Without this the offscreen run would never finish a trial.
    fn keep_drawing(&mut self, client: &mut Client) {
        self.moves += 1;
        client.send(Event::Pointer(VellumPointer {
            id: 0,
            kind: VELLUM_POINTER_MOUSE,
            phase: VELLUM_PHASE_MOVE,
            x: 400.0 + (self.moves % 2) as f32,
            y: 400.0,
            button: 0,
            wheel_x: 0.0,
            wheel_y: 0.0,
            modifiers: 0,
        }));
    }

    /// Called once per frame after the swapper has seen it. Returns the next swap to request
    /// when the previous one has completed. Errors when a swap that was asked for did not end
    /// as the running version, as when its start failed and the previous version came back.
    pub fn poll(&mut self, swapper: &Swapper, client: &mut Client) -> Result<Option<Kind>, String> {
        if swapper.on_trial() {
            self.keep_drawing(client);
            return Ok(None);
        }
        if let Some(commit) = self.in_flight.take() {
            let running = client.build_info();
            if !running
                .as_deref()
                .is_some_and(|info| info.contains(&commit))
            {
                return Err(format!(
                    "swap to {commit} did not complete; the library running is {running:?}"
                ));
            }
            self.completed += 1;
            if self.measure && (self.completed == 1 || self.queue.is_empty()) {
                match memory::resident_bytes() {
                    Some(bytes) => println!(
                        "test-hook: resident {bytes} swaps {} commit {commit}",
                        self.completed
                    ),
                    None => return Err("this system gives no resident memory reading".into()),
                }
            }
        }
        let Some(next) = self.queue.pop_front() else {
            return Ok(None);
        };
        self.in_flight = Some(next.clone());
        Ok(Some(Kind::Swap(next)))
    }
}
