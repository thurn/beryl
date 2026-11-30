//! Clocked host inputs, extra time between views of synthetic recordings, and when each view
//! was given.

use crate::client;
use client::Input;
use kit_ui::input::Input as DeviceInput;
use std::sync::Arc;

use super::{Duration, Page, REPLY_DELAY, STILL_LIMIT};
use kit_frame::frame::Wake;
use kit_ui::input::Pointer;

#[derive(Default)]
pub(super) struct Cues {
    moves: Arc<[(u64, Pointer)]>,
    after_last_view: bool,
    pub(super) next: usize,
    pause: Option<(usize, Duration)>,
}

impl Cues {
    pub(super) fn fresh(&self) -> Self {
        Self {
            moves: Arc::clone(&self.moves),
            after_last_view: self.after_last_view,
            next: 0,
            pause: self.pause,
        }
    }

    pub(super) fn done(&self) -> bool {
        self.next == self.moves.len()
    }
}

impl Page {
    /// When the client was given each view so far, in nanoseconds since the recording's start,
    /// in the order they arrived.
    #[must_use]
    pub fn views_given_at(&self) -> Vec<u64> {
        (self.inputs.iter().zip(&self.given_at))
            .filter(|(input, _)| matches!(input, Input::Update(_)))
            .map(|(_, &at)| at)
            .collect()
    }

    /// Adds mouse events in time order, all after the initial frame.
    pub fn set_pointer_moves(&mut self, moves: Vec<(u64, Pointer)>) {
        self.set_moves(moves, false);
    }

    /// Adds mouse events after the recording's last view. They cannot advance the clock past
    /// an earlier view's reply while the driver is finding the recording's check times.
    pub fn set_end_pointer_moves(&mut self, moves: Vec<(u64, Pointer)>) {
        self.set_moves(moves, true);
    }

    fn set_moves(&mut self, moves: Vec<(u64, Pointer)>, after_last_view: bool) {
        self.cues.moves = moves.into();
        self.cues.after_last_view = after_last_view;
        self.cues.next = 0;
        self.moments = None;
        self.steps = None;
    }

    /// Waits for `delay` after `released` views have been received and the table rests.
    pub fn set_reply_delay(&mut self, released: usize, delay: Duration) {
        self.cues.pause = Some((released, delay));
    }

    pub(super) fn reply_delay(&self) -> Duration {
        match self.cues.pause {
            Some((released, delay)) if self.released == released => delay,
            _ => REPLY_DELAY,
        }
    }

    fn next_pointer(&self) -> Option<(u64, Pointer)> {
        if self.cues.after_last_view && self.released < self.views.len() {
            return None;
        }
        self.cues.moves.get(self.cues.next).copied()
    }

    pub(super) fn give_cues(&mut self) {
        while let Some((at, pointer)) = self.next_pointer() {
            if at > self.now {
                break;
            }
            self.cues.next += 1;
            self.give(Input::Device(DeviceInput::Pointer(pointer)));
        }
    }

    pub(super) fn next_frame(&self) -> u64 {
        let wake = match self.client.wake() {
            Wake::Now => self.now + self.tick.0,
            Wake::At(time) => time.max(self.now + 1),
            Wake::Never => u64::MAX,
        };
        // A frame falls when each notice ends, so that the first frame at rest after a notice
        // that outlasted its script is at the same time however often the clock was stopped. A
        // reply due while the notice still showed is given then.
        let wake = self
            .client
            .notice_end()
            .filter(|&end| end > self.now)
            .map_or(wake, |end| end.min(wake));
        self.next_pointer().map_or(wake, |(at, _)| at.min(wake))
    }

    /// Runs the clock until nothing on the table moves.
    ///
    /// # Panics
    ///
    /// When the table is still moving after ten minutes of the clock.
    pub fn still(&mut self) {
        let limit = self.now + STILL_LIMIT.0;
        self.render();
        loop {
            let next = self.next_frame();
            if next == u64::MAX {
                return;
            }
            if next > limit {
                let message = format!("still() ran for {STILL_LIMIT} and the table never rested");
                panic!("{}", self.error(&message));
            }
            self.now = next;
            self.render();
        }
    }
}
