//! A private look pauses the current script until its viewer acknowledges it.

use vellum_protocol::script::{Act, Fact, SeenCards};

use super::{Playing, Show, nanoseconds};

pub(super) fn look_in(act: &Act) -> Option<&SeenCards> {
    match act {
        Act::Set {
            fact: Fact::SeenCards { look },
        } => Some(look),
        _ => None,
    }
}

impl Playing {
    pub(super) fn seen_time(&self) -> Option<u64> {
        let (step, _) = self.compiled.seen.get(self.seen)?;
        Some(self.real(nanoseconds(self.compiled.laid[*step].from)))
    }

    pub(super) fn presentation_time(&self, now: u64) -> u64 {
        self.seen_time().map_or(now, |pause| now.min(pause))
    }
}

impl Show {
    /// The private browser at the playback cursor, with an identity unique to this show.
    #[must_use]
    pub fn seen_cards(&self, now: u64) -> Option<((usize, usize), &SeenCards)> {
        let playing = self.playing.as_ref()?;
        let time = playing.seen_time()?;
        let (_, look) = playing.compiled.seen.get(playing.seen)?;
        (now >= time).then_some(((playing.number, playing.seen), look))
    }

    /// When the current browser first stopped playback.
    #[must_use]
    pub fn seen_cards_at(&self, now: u64) -> Option<u64> {
        self.playing.as_ref()?.seen_time().filter(|&at| now >= at)
    }

    /// Continues the presentation from the private browser. This is a local input, with no
    /// command to the session or answer in the rules log.
    pub fn acknowledge_seen_cards(&mut self, now: u64) -> bool {
        let Some(playing) = &mut self.playing else {
            return false;
        };
        let Some(at) = playing.seen_time().filter(|&at| now >= at) else {
            return false;
        };
        if let Some(record) = self.history.as_mut().and_then(|history| {
            playing
                .number
                .checked_sub(self.recorded_from)
                .and_then(|i| history.get_mut(i))
        }) {
            let (step, _) = playing.compiled.seen[playing.seen];
            record
                .pauses
                .push((nanoseconds(playing.compiled.laid[step].from), now - at));
        }
        playing.seen += 1;
        playing.start += now - at;
        playing.affect(&mut self.effects);
        playing.announce(&mut self.notices, self.table.data().notices);
        self.prepared = None;
        true
    }
}
