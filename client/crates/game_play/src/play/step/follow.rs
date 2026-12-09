//! Moves cards and abilities that follow a step's layout change (`Motion::follow`), and keeps
//! each follower's resting `Place` current when a step moves it between containers.

use game_table::table::{Place, Table, Turn};
use kit_base::pose::Pose;
use vellum_protocol::protocol::ZoneName;

use super::super::record::Cause;
use super::Motion;
use super::fade::{Regrouped, regroup_fade, retarget};
use super::room::only_height;
use crate::verbs::{self, Interval};

impl Motion<'_> {
    /// Carries a follower to its new resting pose over the step's room interval, or moves
    /// it at the start of the step when it appears, leaves or takes an instant change.
    pub(super) fn follow(
        &mut self,
        table: &Table,
        slot: usize,
        number: usize,
        own: Interval,
        (room, regroup): (Interval, Option<Interval>),
        still: bool,
    ) {
        let place_changed = self.follower_place_change(slot);
        let after = self.fresh.rests.get(slot).and_then(Option::as_ref);
        let regroup = regroup.filter(|_| {
            after.is_some_and(|rest| {
                matches!(
                    rest.place,
                    Place::Card {
                        zone: ZoneName::Hand,
                        ..
                    }
                )
            })
        });
        // A card that goes into or out of a scrolled window without moving changes at the end
        // of the slide that closes up the cards around it, not at the end of the step: the
        // slide can end earlier, and until then a card that is leaving the window lies under
        // the card that slides into its place.
        let changes_at = self.slide_room(slot, own, regroup.unwrap_or(room)).to;
        if self.show_or_hide(slot, number, changes_at) {
            self.record_follower_place(slot, own.to, number, place_changed);
            return;
        }
        let before = self
            .rests
            .rests
            .get(slot)
            .and_then(Option::as_ref)
            .map(|rest| &rest.pose);
        let after = self.fresh.rests.get(slot).and_then(Option::as_ref);
        let after = after.map(|rest| &rest.pose);
        if still && regroup.is_none() {
            if let Some((segment, cause)) =
                self.change(slot, (before.copied(), after.copied()), number, own)
            {
                self.record_follower_place(slot, segment.start, number, place_changed);
                self.push(slot, segment, cause);
            }
            return;
        }
        let (segment, cause) = match (before, after) {
            (Some(&before), Some(&after)) => {
                if still && before == after {
                    return;
                }
                let room = self.slide_room(slot, own, regroup.unwrap_or(room));
                if let Some(done) =
                    self.follow_existing(table, slot, number, (room, regroup), (&before, &after))
                {
                    if done {
                        self.record_follower_place(slot, room.from, number, place_changed);
                    }
                    return;
                }
                let from = self.placed(slot, room.from).unwrap_or(before);
                // A change in draw height alone does not count towards the beat's duration.
                if only_height(from, after) {
                    (
                        verbs::instant(from, after, room.from),
                        Cause::Change(number),
                    )
                } else {
                    (verbs::slide(from, after, room), Cause::Slide(number))
                }
            }
            (Some(_), None) => {
                let from = self.pose(slot, own.from);
                let gone = Pose {
                    opacity: 0.0,
                    ..from
                };
                (verbs::instant(from, gone, own.from), Cause::Change(number))
            }
            (None, Some(after)) => {
                let unseen = Pose {
                    opacity: 0.0,
                    ..*after
                };
                (
                    verbs::instant(unseen, *after, own.from),
                    Cause::Change(number),
                )
            }
            _ => return,
        };
        self.record_follower_place(slot, segment.start, number, place_changed);
        self.push(slot, segment, cause);
        if matches!(cause, Cause::Slide(_)) && segment.end() > own.to {
            self.note_closing(Some(slot), segment.end(), number);
        }
    }

    /// Handles a follower that stays present when hand regrouping, retargeting or pile settling
    /// already disposes of its track; returns `Some(true)` if its resting place changed now, or
    /// `Some(false)` if it settled in a pile and needs no place turn.
    fn follow_existing(
        &mut self,
        table: &Table,
        slot: usize,
        number: usize,
        (room, regroup): (Interval, Option<Interval>),
        (before, after): (&Pose, &Pose),
    ) -> Option<bool> {
        let track = self.tracks.get_mut(slot);
        if regroup.is_some() {
            match regroup_fade(track, &mut self.segments, slot, room, before, after) {
                Regrouped::No => {}
                Regrouped::Moved => return Some(true),
                Regrouped::Split(slide, rest) => {
                    self.push(slot, slide, Cause::Slide(number));
                    self.push(slot, rest, Cause::Slide(number));
                    return Some(true);
                }
            }
        }
        let track = self.tracks.get_mut(slot);
        if retarget(track, &mut self.segments, slot, room.from, before, after) {
            let tracks = (&mut self.tracks[..], &mut self.segments[..]);
            verbs::fly::reseparate_retargeted(tracks, (slot, room.from), table);
            self.hide_on_arrival(slot);
            return Some(true);
        }
        if self.settles(slot) {
            return Some(false);
        }
        None
    }

    /// The new `Place` of a follower whose container changed in this step, if any.
    fn follower_place_change(&self, slot: usize) -> Option<Place> {
        let before = self
            .rests
            .rests
            .get(slot)
            .and_then(Option::as_ref)
            .map(|rest| rest.place);
        self.fresh
            .rests
            .get(slot)
            .and_then(Option::as_ref)
            .map(|rest| rest.place)
            .filter(|&after| before != Some(after))
    }

    /// Updates a follower's resting place once its segment starts when a step moves it between
    /// containers (for instance, a card exiled with a permanent moving to the exile pile when
    /// that permanent leaves the battlefield), without changing its card record.
    fn record_follower_place(&mut self, slot: usize, at: u64, step: usize, place: Option<Place>) {
        let Some(place) = place else {
            return;
        };
        self.written.turns.push(Turn {
            slot,
            at,
            step,
            record: None,
            place: Some(place),
        });
    }
}
