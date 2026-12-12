//! Clocked host inputs, extra time between views of synthetic recordings, and when each view
//! was given.

use crate::client;
use client::Input;
use std::sync::Arc;

use super::{
    DriverError, Duration, Moment, Name, Offset, Page, REPLY_DELAY, STILL_LIMIT, TICK, plays_on,
};
use kit_frame::frame::Wake;
use kit_ui::input::{Button, Input as DeviceInput, Modifiers, Pointer, PointerKind, PointerPhase};
use vellum_protocol::protocol::Status;

#[derive(Default)]
pub(super) struct Cues {
    moves: Arc<[(u64, Pointer)]>,
    pub(super) end_press: Option<String>,
    pub(super) next: usize,
    pause: Option<(usize, Duration)>,
}

impl Cues {
    pub(super) fn fresh(&self) -> Self {
        Self {
            moves: Arc::clone(&self.moves),
            end_press: self.end_press.clone(),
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
        self.set_moves(moves, None);
    }

    /// Schedules a mouse press once the final view is at rest. Resolving the locator in the
    /// current window lets a captured story replay the press in any window.
    ///
    /// # Errors
    /// If the locator cannot be reached at the end of the recording.
    pub fn set_end_press(&mut self, locator: &str) -> Result<(), DriverError> {
        let end = "end".parse::<Moment>().expect("end is a named moment");
        self.seek(&end)?;
        let rect = self.try_find(locator)?.rect;
        let position = [rect.x + rect.width / 2.0, rect.y + rect.height / 2.0].into();
        let start = self.now;
        self.seek(&Moment::At(Duration(0)))?;

        let moves = [PointerPhase::Down, PointerPhase::Up]
            .into_iter()
            .enumerate()
            .map(|(i, phase)| {
                (
                    start + (i as u64 + 1) * TICK.0,
                    Pointer {
                        id: 0,
                        kind: PointerKind::Mouse,
                        phase,
                        position,
                        button: Button::Primary,
                        wheel: [0.0; 2].into(),
                        modifiers: Modifiers::default(),
                    },
                )
            })
            .collect();
        self.set_moves(moves, Some(locator.to_owned()));
        Ok(())
    }

    fn set_moves(&mut self, moves: Vec<(u64, Pointer)>, end_press: Option<String>) {
        self.cues.moves = moves.into();
        self.cues.end_press = end_press;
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
        if self.cues.end_press.is_some() && self.released < self.views.len() {
            return None;
        }
        self.cues.moves.get(self.cues.next).copied()
    }

    /// The number of views released once the batch of views given with `moment`, a view or a
    /// prompt, has been given: views go out together up to one that asks the viewer something.
    pub(super) fn batch_end(&self, moment: &Moment) -> Option<usize> {
        let Moment::Named { name, .. } = *moment else {
            return None;
        };
        let first = match name {
            Name::View(number) => (number as usize).checked_sub(1)?,
            Name::Prompt(number) => {
                self.views
                    .iter()
                    .enumerate()
                    .filter(|(_, update)| matches!(update.view.status, Status::Deciding { .. }))
                    .nth((number as usize).checked_sub(1)?)?
                    .0
            }
            _ => return None,
        };
        let end = (first..self.views.len()).find(|&index| !plays_on(&self.views[index]))?;
        Some(end + 1)
    }

    /// After a seek that held the reply to a view's batch, the table rested at the view's own
    /// moment, not at an offset after it: moving the rest to the offset time would delay every
    /// later reply, and with it the rest of the recording.
    pub(super) fn rest_at(
        &mut self,
        moment: &Moment,
        held: Option<usize>,
    ) -> Result<(), DriverError> {
        let Moment::Named { name, .. } = *moment else {
            return Ok(());
        };
        if held != Some(self.released) {
            return Ok(());
        }
        let moment = Moment::Named {
            name,
            offset: Offset::default(),
        };
        let at_rest = self.time_of(&moment)?;
        if self.rest_since.is_some_and(|rest| rest < at_rest) {
            self.rest_since = Some(at_rest);
        }
        Ok(())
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
            self.render_state = super::RenderState::Dirty;
            self.render();
        }
    }
}
