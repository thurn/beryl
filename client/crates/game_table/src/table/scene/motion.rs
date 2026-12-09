//! What moves on the table while a script plays (`Motion`), and when a card takes a step's
//! record and resting place (`Turn`).

use vellum_protocol::protocol::{ObjectView, PlayerView, ZoneName};
use vellum_protocol::script::{Act, Fact};

use super::Objects;
use crate::table::Place;
use kit_space::motion::Track;

/// What moves while a script plays: a track for each object that moves, by slot, and for each
/// ability that moves, by number; the time on the script's clock; and the scene objects at
/// rest in the view the script leads to.
#[derive(Clone, Copy, Debug)]
pub struct Motion<'a> {
    pub tracks: &'a [Track],
    /// Sorted by number.
    pub ability_tracks: &'a [(u32, Track)],
    pub t: u64,
    /// The objects and resting places in the view the script leads to.
    pub finals: &'a Objects,
    pub view: &'a PlayerView,
    /// When cards show the record the script leads to, where a step says (`Turn`), sorted by
    /// slot and then time.
    pub turns: &'a [Turn],
    /// Pile counts applied as steps change where cards are drawn.
    pub pile_counts: &'a [PileCount],
    /// The zones the script's steps put cards in, and when, sorted by slot and then time
    /// (`ZoneChange`).
    pub zones: &'a [ZoneChange],
    /// The card whose track starts where the pointer released it.
    pub pointer_handoff: Option<usize>,
}

/// A step of the script begins to put the card in `slot` into `zone` at `at` on the script's
/// clock, or, with no `zone`, takes it out of the game, as a token that leaves the battlefield
/// is. `step` is the number of the step. While a script plays, the record a card is drawn with
/// may already be the one the script leads to: a spell cast and resolved in one script waits on
/// the stack with its graveyard record. These say where the card is between the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneChange {
    pub slot: usize,
    pub at: u64,
    pub step: usize,
    pub zone: Option<ZoneName>,
}

impl ZoneChange {
    pub fn order(&self) -> (usize, u64, usize) {
        (self.slot, self.at, self.step)
    }
}

/// Where a frame reads a card's record while a script plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordAt {
    /// The record carried by step `index` in beat `beat` of the playing script.
    Step { beat: u16, index: u16 },
    /// The record in the view the script leads to (`Motion::view`).
    After,
}

/// From `at` on the script's clock, the card in `slot` shows `record` (keeping its previous
/// record when `record` is `None`) and rests at `place` (keeping its previous place when
/// `place` is `None`). Sorted by `(slot, at, step)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    pub slot: usize,
    pub at: u64,
    pub step: usize,
    pub record: Option<RecordAt>,
    pub place: Option<Place>,
}

impl Turn {
    pub fn order(&self) -> (usize, u64, usize) {
        (self.slot, self.at, self.step)
    }
}

/// A new pile count for a card when a step changes its placement.
#[derive(Clone, Copy, Debug)]
pub struct PileCount {
    pub slot: usize,
    pub at: u64,
    pub step: usize,
    pub copies: u64,
}

impl PileCount {
    pub fn order(&self) -> (usize, u64, usize) {
        (self.slot, self.at, self.step)
    }
}

impl<'a> Motion<'a> {
    /// The turns this script has applied to `slot` by its time, in chronological order.
    fn turns_for(&self, slot: usize) -> &[Turn] {
        let first = self.turns.partition_point(|turn| turn.slot < slot);
        let end = self
            .turns
            .partition_point(|turn| (turn.slot, turn.at) <= (slot, self.t));
        &self.turns[first.min(end)..end]
    }

    /// The latest resting place this script has applied to `slot` by its time.
    pub(super) fn place_at(&self, slot: usize) -> Option<Place> {
        self.turns_for(slot)
            .iter()
            .rev()
            .find_map(|turn| turn.place)
    }

    /// The `ObjectView` that `source` names for `slot`.
    pub(super) fn record_for(&self, slot: usize, source: RecordAt) -> Option<&'a ObjectView> {
        match source {
            RecordAt::Step { beat, index } => {
                let act = &self
                    .view
                    .script
                    .as_ref()?
                    .beats
                    .get(usize::from(beat))?
                    .get(usize::from(index))?
                    .act;
                if let Some(object) = act.object()
                    && usize::from(object.slot.0) == slot
                {
                    return Some(object);
                }
                if let Act::Set {
                    fact: Fact::ShuffledLibrary { cards, .. },
                } = act
                {
                    return cards
                        .iter()
                        .rev()
                        .find(|object| usize::from(object.slot.0) == slot);
                }
                None
            }
            RecordAt::After => {
                let last = self.finals.cards.get(slot)?.as_ref()?;
                self.view.objects.get(last.view_index as usize)
            }
        }
    }

    /// The `ObjectView` currently shown for `slot` at this script time, if a step has set one.
    #[must_use]
    pub fn record_at(&self, slot: usize) -> Option<&'a ObjectView> {
        self.turns_for(slot)
            .iter()
            .rev()
            .find_map(|turn| turn.record.and_then(|record| self.record_for(slot, record)))
    }

    /// The last two zone changes this script has begun for the card in `slot` by its time, the
    /// latest last.
    pub(super) fn zone_changes(&self, slot: usize) -> (Option<ZoneChange>, Option<ZoneChange>) {
        let first = self.zones.partition_point(|change| change.slot < slot);
        let end = self
            .zones
            .partition_point(|change| (change.slot, change.at) <= (slot, self.t));
        let begun = &self.zones[first.min(end)..end];
        match begun {
            [] => (None, None),
            [last] => (None, Some(*last)),
            [.., before, last] => (Some(*before), Some(*last)),
        }
    }

    /// The last pile count this script applied to the card in `slot`.
    pub(super) fn copies(&self, slot: usize) -> Option<u64> {
        let end = self
            .pile_counts
            .partition_point(|change| (change.slot, change.at) <= (slot, self.t));
        self.pile_counts[..end]
            .last()
            .filter(|change| change.slot == slot)
            .map(|change| change.copies)
    }
}

impl super::Table {
    /// A card waiting between steps can still be drawn in an earlier zone while its record
    /// already names its destination. A press would act on the card before it arrives.
    pub(super) fn waiting_between_zones(&self, slot: usize, motion: Motion<'_>) -> bool {
        motion.tracks.get(slot).is_some_and(|track| {
            track.begun(motion.t)
                && !track.settled(motion.t)
                && !track.moving(motion.t)
                && self.objects.card_place(slot) != motion.finals.card_place(slot)
        })
    }

    /// An arriving creature's effect waits for the zone change's motion to finish. A tap or
    /// another motion on the battlefield keeps the effect attached to the creature.
    pub(super) fn landed(&self, slot: usize, motion: Option<Motion<'_>>) -> bool {
        let Some(motion) = motion else {
            return true;
        };
        let (_, arrival) = motion.zone_changes(slot);
        let Some(arrival) = arrival else {
            return self
                .objects
                .cards
                .get(slot)
                .copied()
                .flatten()
                .is_some_and(|rest| rest.place.on_battlefield());
        };
        arrival.zone == Some(ZoneName::Battlefield)
            && motion.tracks.get(slot).is_none_or(|track| {
                track.segments().iter().all(|segment| {
                    segment.end() <= motion.t
                        || segment.step.is_none_or(|step| step.number != arrival.step)
                        || !segment.shifts()
                })
            })
    }

    /// The table transitions contributing to one card's drawn pose at this moment.
    pub fn transitions_for_probe(&self, slot: usize, now: u64) -> Vec<&'static str> {
        let Some(mut object) = self.objects.cards.get(slot).copied().flatten() else {
            return Vec::new();
        };
        [
            (self.slide_look(slot, &mut object, now), "row scroll"),
            (self.tray_look(slot, &mut object, now), "tray transition"),
            (
                self.shown_look(slot, &mut object, now),
                "screen box transition",
            ),
        ]
        .into_iter()
        .filter_map(|(active, name)| active.then_some(name))
        .collect()
    }
}
