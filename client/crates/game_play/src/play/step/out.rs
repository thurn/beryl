//! What a verb writes for one step (`StepOut`), and what the verbs of a script have written so
//! far (`Written`).

use vellum_protocol::protocol::{PlayerDesignation, Side};
use vellum_protocol::script::{Act, Fact, Subject, Turn as TurnStep, Verb};

use crate::hud::counts::{Count, CountChange};
use crate::light::{SpanChange, StreakRun};
use crate::notice::NoticeRun;
use crate::play::{DesignationChange, TurnChange};
use crate::verbs::{self, Interval};
use game_table::table::{PileCount, Place, RecordAt, Turn, ZoneChange};
use kit_base::pose::{Pose, Segment};

/// What the verbs of a script have written so far, beside the segments `Motion` adds to its
/// tracks. Kept between steps, so that a step need not allocate it.
#[derive(Default)]
pub(crate) struct Written {
    /// The segments of the step being played, by slot, until `Motion` adds them to its tracks.
    pub(super) segments: Vec<(usize, Segment)>,
    /// The same for abilities, by number.
    pub(super) ability_segments: Vec<(u32, Segment)>,
    pub spans: Vec<SpanChange>,
    pub streaks: Vec<StreakRun>,
    pub notices: Vec<NoticeRun>,
    pub counts: Vec<CountChange>,
    pub turn_changes: Vec<TurnChange>,
    pub designation_changes: Vec<DesignationChange>,
    pub turns: Vec<Turn>,
    pub pile_counts: Vec<PileCount>,
    pub zones: Vec<ZoneChange>,
}

/// What a verb writes for one step.
pub struct StepOut<'a> {
    pub(super) number: usize,
    pub(super) own: Interval,
    pub(super) subject: Option<Subject>,
    pub(super) from: Option<Pose>,
    pub(super) to: Option<Pose>,
    pub(super) written: &'a mut Written,
}

impl StepOut<'_> {
    /// Gives `subject` `segment`, made by this step's verb. A player has no scene object to
    /// move: a segment for one is dropped.
    pub fn segment(&mut self, subject: Subject, segment: Segment) {
        match subject {
            Subject::Object { slot } => self.written.segments.push((usize::from(slot.0), segment)),
            Subject::Ability { id } => self.written.ability_segments.push((id, segment)),
            Subject::Player { .. } => {}
        }
    }

    /// The subject is at `to` from `own.from` on: an instant change. One that changes nothing
    /// needs no segment.
    pub fn instant(&mut self) {
        if let (Some(subject), Some(from), Some(to)) = (self.subject, self.from, self.to)
            && from != to
        {
            self.segment(subject, verbs::instant(from, to, self.own.from));
        }
    }

    /// A player's life total or unspent mana is set, as the step begins.
    pub fn count(&mut self, count: Count) {
        self.written.counts.push(CountChange {
            count,
            at: self.own.from,
            step: self.number,
        });
    }

    /// A span begins or ends.
    pub fn span(&mut self, change: SpanChange) {
        self.written.spans.push(SpanChange {
            step: self.number,
            ..change
        });
    }

    /// Mana or damage streams from one thing to another.
    pub fn streak(&mut self, run: StreakRun) {
        self.written.streaks.push(StreakRun {
            step: self.number,
            ..run
        });
    }

    /// The card `subject` shows the record the script leads to from `at` on, and the one the
    /// table showed before the script until then (`Turn`). Anything but a card is left as it is.
    pub fn turn(&mut self, subject: Subject, at: u64) {
        if let Subject::Object { slot } = subject {
            self.written.turns.push(Turn {
                slot: usize::from(slot.0),
                at,
                step: self.number,
                record: Some(RecordAt::After),
                place: None,
            });
        }
    }

    /// Notes the zone `act`, this step's act, puts a card in as the step begins (`ZoneChange`):
    /// where a card flies or appears, or where it goes as it vanishes, or nowhere for one that
    /// leaves the game. An act that leaves a card in its zone notes nothing.
    pub fn enters(&mut self, act: &Act) {
        let (slot, zone) = match act {
            Act::Fly { object, .. } | Act::Appear { object, .. } => {
                (object.slot, Some(object.zone))
            }
            Act::Vanish {
                subject: Subject::Object { slot },
                object,
                ..
            } => (*slot, object.as_ref().map(|object| object.zone)),
            _ => return,
        };
        self.written.zones.push(ZoneChange {
            slot: usize::from(slot.0),
            at: self.own.from,
            step: self.number,
            zone,
        });
    }

    /// A step of the turn begins as this step does, which the step row then shows.
    pub fn step_begins(&mut self, turn: TurnStep) {
        self.written.turn_changes.push(TurnChange {
            turn,
            at: self.own.from,
            step: self.number,
        });
    }

    /// `player` holds `designations` from the start of this step on, which their badges then
    /// show.
    pub fn designations(&mut self, player: Side, designations: &[PlayerDesignation]) {
        self.written.designation_changes.push(DesignationChange {
            player,
            designations: designations.to_vec(),
            at: self.own.from,
            step: self.number,
        });
    }

    /// Records when this step's zone changes, card records and resting places take effect during
    /// playback. A card keeps its prior face and place until the step that changes it; a
    /// vanishing card or streak target updates when the step finishes, a flip updates at its
    /// midpoint, and other steps update as they begin.
    pub fn record_turns(
        &mut self,
        act: &Act,
        (beat, index): (usize, usize),
        mut place_of: impl FnMut(usize) -> Option<Place>,
    ) {
        self.enters(act);
        let (Ok(beat), Ok(index)) = (u16::try_from(beat), u16::try_from(index)) else {
            return;
        };
        let record = Some(RecordAt::Step { beat, index });
        if let Act::Flip { object } = act {
            let slot = usize::from(object.slot.0);
            let place = place_of(slot);
            let mut updated = false;
            for turn in self.written.turns.iter_mut().rev() {
                if turn.step != self.number {
                    break;
                }
                if turn.slot == slot {
                    turn.record = record;
                    turn.place = place;
                    updated = true;
                }
            }
            if !updated {
                self.written.turns.push(Turn {
                    slot,
                    at: self.own.from + self.own.duration() / 2,
                    step: self.number,
                    record,
                    place,
                });
            }
            return;
        }
        if let Some(object) = act.object() {
            let slot = usize::from(object.slot.0);
            let at = match act.verb() {
                Verb::Vanish | Verb::Streak => self.own.to,
                _ => self.own.from,
            };
            self.written.turns.push(Turn {
                slot,
                at,
                step: self.number,
                record,
                place: place_of(slot),
            });
            return;
        }
        if let Act::Set {
            fact: Fact::ShuffledLibrary { cards, .. },
        } = act
        {
            for object in cards {
                let slot = usize::from(object.slot.0);
                self.written.turns.push(Turn {
                    slot,
                    at: self.own.from,
                    step: self.number,
                    record,
                    place: place_of(slot),
                });
            }
        }
    }

    /// A banner or pill is shown.
    pub fn notice(&mut self, run: NoticeRun) {
        self.written.notices.push(NoticeRun {
            step: self.number,
            ..run
        });
    }
}
