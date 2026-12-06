//! Mana in a script: a streak from what made it
//! into the spell or ability it pays for, or into the player's pool. A streak from the pool
//! shows mana paying for a spell or ability. What each unit pays for is the engine's word: the
//! entry its mana ability was activated to pay for (`hear.rs`).
//!
//! UI Conventions, "Mana into what it pays for": "Each tapped land glows and sends one streak
//! of its color straight to the spell on the stack ... Mana does not stop at a pool" (Arena,
//! `TbrYIs2juCw 33:32.45`).

use super::build::Builder;
use super::hear::Cause;
use super::{Act, Stream, Subject, Tally};
use crate::protocol::ObjectId;
use crate::protocol::{Mana, ManaPool, Side};

const COLORS: [Mana; 6] = [
    Mana::White,
    Mana::Blue,
    Mana::Black,
    Mana::Red,
    Mana::Green,
    Mana::Colorless,
];

fn amount_of(pool: &mut ManaPool, color: Mana) -> &mut u32 {
    match color {
        Mana::White => &mut pool.white,
        Mana::Blue => &mut pool.blue,
        Mana::Black => &mut pool.black,
        Mana::Red => &mut pool.red,
        Mana::Green => &mut pool.green,
        Mana::Colorless => &mut pool.colorless,
    }
}

impl Builder<'_> {
    /// Mana is made: it streaks from `source` into what it pays for, or counts in its
    /// player's pool. It pays for the spell or ability its mana ability was activated in the
    /// payment of
    /// ([CR 605.3a](https://yawgatog.com/resources/magic-rules/#R6053a): "A player may
    /// activate an activated mana ability whenever they have priority, whenever they are
    /// casting a spell or activating an ability that requires a mana payment, or whenever a
    /// rule or effect asks for a mana payment"), if the table shows that; mana an effect adds,
    /// or a mana ability activated with nothing to pay, stays in the pool.
    pub(super) fn mana(
        &mut self,
        said: Cause,
        (player, source): (Side, Option<ObjectId>),
        color: Mana,
        amount: u8,
    ) {
        let cause = said.subject();
        // A source sacrificed for its mana has no place left on the table: its streak leaves
        // where it lay while it is going from there in the open beat, and comes from nowhere
        // otherwise.
        let from = if matches!(said, Cause::Effect { .. }) {
            said.entry().filter(|&entry| self.stacked(entry))
        } else {
            None
        }
        .or_else(|| {
            source
                .filter(|slot| self.table.objects.contains_key(slot) || self.leaving(*slot))
                .map(|slot| Subject::Object { slot })
        });
        let to = match said {
            Cause::Object { entry, .. } => entry.filter(|&entry| self.stacked(entry)),
            _ => None,
        };
        // If this source made more than the spell or ability could use, show the surplus
        // going into the pool. The view tells us how much of this color is still there.
        let mut end = self.after.player(player).mana;
        let mut mana = self.table.player(player).mana;
        let now = amount_of(&mut mana, color);
        let left = amount_of(&mut end, color).saturating_sub(*now);
        let pooled = u8::try_from(left.min(u32::from(amount))).expect("at most the amount made");
        if let Some(to) = to
            && amount > pooled
        {
            self.streak(from, to, color, amount - pooled, cause);
        }
        if pooled > 0 {
            self.streak(from, Subject::Player { player }, color, pooled, cause);
            *now += u32::from(pooled);
            let tally = Tally::Pool { player, mana };
            self.emit(Act::Count { tally }, cause);
        }
    }

    /// Whether the open beat takes the object in `slot` from sight where it lay.
    fn leaving(&self, slot: ObjectId) -> bool {
        let gone = Subject::Object { slot };
        self.open
            && self.beats.last().is_some_and(|beat| {
                beat.iter()
                    .any(|step| matches!(step.act, Act::Vanish { subject, .. } if subject == gone))
            })
    }

    fn streak(
        &mut self,
        from: Option<Subject>,
        to: Subject,
        color: Mana,
        amount: u8,
        cause: Option<Subject>,
    ) {
        let stream = Stream::Mana { color };
        self.emit(
            Act::Streak {
                from,
                to,
                stream,
                amount: u32::from(amount),
                object: None,
            },
            cause,
        );
    }

    /// What `player`'s pool has lost by the view's end went into `to`: a streak of each
    /// color from the player, and the pool's count.
    pub(super) fn drain(&mut self, player: Side, to: Subject, cause: Option<Subject>) {
        let mut end = self.after.player(player).mana;
        let mut mana = self.table.player(player).mana;
        let from = Some(Subject::Player { player });
        let mut spent = false;
        for color in COLORS {
            let (now, end) = (amount_of(&mut mana, color), *amount_of(&mut end, color));
            if let Some(paid) = now.checked_sub(end).filter(|&paid| paid > 0) {
                *now = end;
                spent = true;
                self.streak(
                    from,
                    to,
                    color,
                    u8::try_from(paid).unwrap_or(u8::MAX),
                    cause,
                );
            }
        }
        if spent {
            let tally = Tally::Pool { player, mana };
            self.emit(Act::Count { tally }, cause);
        }
    }
}
