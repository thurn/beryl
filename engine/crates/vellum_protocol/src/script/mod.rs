//! The script: what one seat's screen does between two views. The session builds one beside each
//! view, per seat; the stage plays it and guesses nothing. A script says what happens, in what
//! order, and how each step is timed ([`Script::timing`], from the design language's data,
//! `data/ui-conventions.json`). It holds no geometry: where things lie is the stage's layout.
//!
//! # Shape
//!
//! A [`Script`] is beats in order; a beat is the [`Step`]s that happen together, in the order
//! a stagger takes them. A step is an [`Act`], one [`Verb`] applied to a card, an ability or a
//! player, and its cause. A beat ends when its last step's motion does.
//!
//! # Names
//!
//! A [`Subject`] names what a step is about, the same across steps and across scripts:
//!
//! - A card or token is its slot, the `slot` of its [`ObjectView`]. A card keeps its slot for
//!   the whole game, through every zone. Only a token's or a copy's slot is used again, and
//!   only after a `vanish` step with no record has ended it: from an `appear` to that `vanish`
//!   a slot is one thing, and the stage keeps one node for it.
//! - An ability on the stack is a number the session gives it as the engine says it arrived there
//!   (the session's `Names`), from 1 and never used again, the same for both seats: a view's stack
//!   does not name its abilities.
//! - A player is a [`Side`].
//!
//! # The table and replay
//!
//! The *table* ([`Table`]) is the part of a [`PlayerView`] a script accounts for: `objects`,
//! `battlefield`, `stack`, each player's `life`, `mana`, `library` and `graveyard`, and the
//! turn's `number`, `active` and `step`. Its stack is the view's made the same for both seats
//! ([`Table::of`]): a spell or ability is on it until it has resolved, also while its
//! resolution asks the viewer something, and a spell only while its card is on the stack.
//! Replaying a script over the table of the view before gives the table of the view it came
//! with, exactly (K24), so a change no step shows is a failed check ([`failure`]), which a
//! debug build runs on every script it builds. The stage holds the same table and shows it
//! after every step, without the view that follows.
//!
//! Each step carries all of what it changes. A step with an object's record replaces that
//! slot's record. An object that changes zones or has an explicit index leaves its old
//! position and joins the destination at `at`, or at the end when no index is given. Manual
//! views carry hand, exile and sideboard order in `PlayerView.table.orders`. An object
//! leaving the stack takes its item with it, and one arriving there brings its `item`.
//! [`Act`] says the rest, verb by verb.
//!
//! Everything else in a view is prompt and chrome, replaced whole when the script ends:
//! `status` and its decision, `stops`, `pending_attackers`, `undone`, the turn's `priority`,
//! `starting` and `flip_winner`, and each player's `lands_played`, `land_plays_left`,
//! `mulligans`, `mulligan` and `emblems`. How the game ended is chrome too: the result shows
//! once the script that ended it has played.
//!
//! # Spans
//!
//! An arrow, a line, a mark and a lift are never recomputed from a view. A step begins one and
//! a later step ends it ([`Span`]), in the same script or in another; between the two the
//! stage keeps it drawn. A view's `handling` is the lift the script begins and ends.
//!
//! A screen holds the spans its scripts have left open ([`Open`]) and its next script
//! ends them. The arrows and lines are the ones its table calls for (`spans.rs`): from each spell
//! and ability on the stack to its targets, from each ability to its source on the battlefield,
//! from each blocker to its attacker, and from each attacker to what it attacks where a
//! planeswalker could be attacked. One ends in a beat of its own before the beat that moves either
//! of its ends, and is not drawn again at a card that changed zones. A script draws no mark: all
//! six are a prompt's, which the session's prompt state will give
//!
//! Spans change no table, so replay cannot hold them. In a debug build, each adapter runs
//! [`carried`] alongside the replay check for every script it builds.
//!
//! # Mana
//!
//! Mana is a `streak` from what made it into the spell or ability it pays for, and a `count`
//! of the pool for what stays there; what a pool has lost streaks from its player
//! (`mana.rs`).
//!
//! # Reset
//!
//! A seat's first script, and the script beside an undone view, has [`Script::reset`]: the stage
//! drops its table and every span and takes the view's table as it stands, with no card motion.
//! Spans begin at once, and announcements play over the reset table. A stage with no table yet
//! takes the first view as it stands (a page reloaded into a game in progress), whose script was
//! written for a screen that had the view before. A page that shows first a view other than its
//! seat's first has the session's `Follow` write that view a reset of its own.
//!
//! # Building
//!
//! The session's `Screen` is what one seat last showed; the session keeps one per seat and asks it
//! for the script beside each view. The events become steps in order, played on the table as they
//! are written (`build.rs`, `moves.rs`, `mana.rs`), each with the spans it ends and begins
//! (`spans.rs`); what the view's table then has that no event told closes the script (`settle.rs`).
//! What an event came from, what its mana pays for and which stack entry it is about are the
//! engine's word, which the session hands the screen beside the view (the session's `Heard`, see
//! Cause): the builder follows the stack by the engine's arrivals and departures, and guesses none
//! of it. Which events happen at once is the engine's word too: the events of one group are one
//! beat. What the stage shows as one beyond that, and in what order within a beat, is presentation
//! (`staging.rs`), each rule read from the tags and citing the UI Conventions entry or the Arena
//! moment it follows.
//!
//! # Hidden information
//!
//! A script is built from its seat's views and events, and every record in it is that seat's
//! [`ObjectView`]: a card the seat has not seen has no name here either. What the seat may not
//! see has no step, rather than a masked one.
//!
//! # Reveals
//!
//! A card an effect reveals is a `showcase` step: it is held up to be read where it lies, and
//! the stage keeps its face in its "Revealed Cards" pile, which is chrome. The engine says
//! which cards are revealed and whose effect reveals them ([`GameEvent::Reveal`]); a seat's
//! own reveal has no step for it, since it already knows the card; a face-down permanent that leaves for a
//! hand or a library is revealed as it goes, which its move says (`moves.rs`). A revealed
//! card whose next move takes it to a zone that shows its face has no step: its flight
//! shows it.
//!
//! # Cause
//!
//! [`Step::cause`] names the spell, ability, permanent or player a step comes from; none is
//! the rules of the game (a turn-based action, a state-based action). It is the engine's: the
//! tag the engine keeps beside each event it records says a player's own action (a cast, a cost, a trigger put
//! on the stack), the effect of the resolving spell or ability, down to its leaving the
//! stack, or the effect of an ability that never was on the stack, as a land's mana is. A
//! step that shows an event has that event's cause, and the rule invariants hold every step
//! to a cause that was there when it ran (`check.rs`). A step `settle.rs` writes for what no
//! event told has none. The tags stay in the session: the stage reads the script alone.
//!
//! # Sound
//!
//! A sound follows a step: its verb, with the zones and the reason of a `fly`, `appear` or
//! `vanish`, the direction of a `tap`, what a `count` counts and whether that rose from the
//! table's value, and whose doing it is, by its cause or its record's controller.

mod act;
pub mod check;
pub mod replay;
mod table;
mod text;
mod timing;
mod verb;

use serde::{Deserialize, Serialize};

pub use act::{Act, AffectTone, Fact, Notice, SeenCards, Stream, Tally};
pub use check::{Open, carried};
pub use replay::{failure, replay};
pub use table::{Entry, Piles, Table, Turn};
pub use text::wire;
pub use timing::{
    Curve, Edge, OwnStep, OwnTiming, OwnTimings, Phase, Room, StepEffect, StepTiming, case_of,
    effects_of, mover_of, own_timings, time_script, timing_of,
};
pub use verb::{Arrow, Mark, Span, Verb};

#[cfg(doc)]
use crate::protocol::{GameEvent, ObjectView, PlayerView};
use crate::protocol::{ObjectId, Side, ZoneName};

/// What one seat's screen does between the view before and the view this came with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Script {
    /// The stage starts over from the view's table, with no motion: a seat's first view, and
    /// an undone one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset: Option<Reset>,
    /// In order; the steps of one beat happen together.
    pub beats: Vec<Vec<Step>>,
    /// How each step is played: one entry for each step, in the order the steps are played,
    /// every step of the first beat, then every step of the second, and so on
    /// ([`time_script`]). Both clients play it as it is.
    #[serde(default)]
    pub timing: Vec<StepTiming>,
}

impl Script {
    /// The script with each of its steps timed ([`time_script`]) as it plays over `before`:
    /// the table of the view before, or with a reset, the table of the view it came with.
    #[must_use]
    pub fn timed(mut self, before: &Table) -> Script {
        self.timing = time_script(&self, before);
        self
    }

    /// An upper bound on how many spells or abilities enter the stack during playback.
    pub fn stack_arrivals(&self) -> usize {
        self.beats
            .iter()
            .flatten()
            .filter(|step| match &step.act {
                Act::Emerge { .. } => true,
                Act::Fly { from, object, .. } | Act::Appear { from, object, .. } => {
                    object.zone == ZoneName::Stack && *from != ZoneName::Stack
                }
                _ => false,
            })
            .count()
    }

    /// How many steps it has, in all its beats.
    pub fn steps(&self) -> usize {
        self.beats.iter().map(Vec::len).sum()
    }
}

/// A fresh start from a view.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reset {
    /// The numbers of the abilities on the view's stack, bottom first.
    pub abilities: Vec<u32>,
}

/// One verb applied to one thing, and what it came from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub act: Act,
    /// The spell, ability, permanent or player responsible; none for the rules of the game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<Subject>,
}

/// A card, an ability on the stack or a player: what a step is about, an end of an arrow, or
/// a cause.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Subject {
    /// A card or token, by slot. A spell on the stack is its card.
    Object {
        slot: ObjectId,
    },
    /// An ability on the stack, by the number its `emerge` gave it.
    Ability {
        id: u32,
    },
    Player {
        player: Side,
    },
}
