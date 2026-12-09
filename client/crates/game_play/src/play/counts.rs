//! The life totals and pools the table shows, and those the scripts still to play will set,
//! for the client to lay out their floats ahead (`hud::counts`).

use vellum_protocol::protocol::PlayerView;

use super::{Playing, Show};
use crate::hud::counts::{CountChange, Counts};

impl Playing {
    /// Gives `counts` each count change of the script whose real time is at or before `now`, in
    /// order, that it has not given yet.
    pub(super) fn give_counts(&mut self, now: u64, counts: &mut Counts) {
        while let Some(change) = self.compiled.counts.get(self.counts_given) {
            if self.real(change.at) > now {
                break;
            }
            counts.apply(change);
            self.counts_given += 1;
        }
    }
}

impl Show {
    /// The life totals and pools the table shows: those of the view shown, changed by each
    /// `count` step of the playing script as it begins.
    #[must_use]
    pub fn counts(&self) -> &Counts {
        &self.counts
    }

    /// The count changes still to come, in the order they play, each script's with the view
    /// it leads to: the rest of the playing script's, then each waiting script's.
    pub fn coming_counts(&self) -> impl Iterator<Item = (&[CountChange], &Counts)> {
        let playing = self.playing.as_ref().map(|playing| {
            (
                &playing.compiled.counts[playing.counts_given..],
                &playing.rest_counts,
            )
        });
        let waiting = self
            .waiting
            .iter()
            .map(|waiting| (waiting.compiled.counts.as_slice(), &waiting.rest_counts));
        playing.into_iter().chain(waiting)
    }

    /// The views still to be shown, in playback order.
    pub fn coming_views(&self) -> impl Iterator<Item = &PlayerView> {
        self.playing
            .as_ref()
            .and_then(|playing| playing.update.as_ref())
            .map(|update| &update.view)
            .into_iter()
            .chain(self.waiting.iter().map(|waiting| &waiting.update.view))
    }
}
