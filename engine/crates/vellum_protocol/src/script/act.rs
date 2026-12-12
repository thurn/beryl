//! What a step does: one variant per [`Verb`], carrying all that it changes on the table.

use serde::{Deserialize, Serialize};
use vellum_messages::Msg;

use super::{Arrow, Mark, Span, Subject, Verb};
use crate::protocol::ObjectId;
use crate::protocol::{
    CardHandling, Counter, LossReason, Mana, ManaPool, NamedCounter, ObjectView, PlayerDesignation,
    Side, StackItem, Step as TurnStep, TablePhase, Why, ZoneName, ZoneRef,
};

/// A verb with what it is applied to. An `object` is always the object's whole record once
/// the step is done, and replaces the one the table held.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "verb", rename_all = "camelCase")]
pub enum Act {
    /// The object travels to where its record puts it: another zone, another controller's
    /// side, another position in its own zone, or onto the permanent it is now attached to.
    Fly {
        from: ZoneName,
        why: Why,
        object: ObjectView,
        /// The destination index after removing this card from its old position. Count from
        /// the bottom of a pile, the left end of a hand or the first permanent. With no
        /// index, the card joins the end of a new pile or stays where it was in the same one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<u16>,
        /// The spell it becomes, when it goes to the stack.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item: Option<StackItem>,
        /// Where an anonymous flight starts when the old slot was forgotten.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<ZoneRef>,
    },
    /// The object is at its place with no flight: a new one (a token, a copy) from
    /// [`ZoneName::Nowhere`], or a card from another zone. `at` and `item` are a `fly`'s.
    Appear {
        from: ZoneName,
        why: Why,
        object: ObjectView,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item: Option<StackItem>,
    },
    /// The card or ability goes from where it is with no flight, as `why` says: destroyed,
    /// exiled, sacrificed, countered, returned, resolved. A card is then where `object` puts
    /// it. With no `object`, the subject is no more: an ability leaves the stack, or a token
    /// or copy ceases to exist and frees its slot.
    Vanish {
        subject: Subject,
        from: ZoneName,
        why: Why,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        object: Option<ObjectView>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<u16>,
    },
    /// The ability `item` goes on top of the stack, out of its source if it names one, and is
    /// ability `id` from here on.
    Emerge {
        id: u32,
        item: StackItem,
        /// Bottom-first stack position on a manual table.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<u16>,
    },
    /// The object turns over in place: its record's `facing`, or whether it has a name, says
    /// which way.
    Flip {
        object: ObjectView,
    },
    /// The permanent taps or untaps, as its record's `tapped` says.
    Tap {
        object: ObjectView,
    },
    /// The creature in `source` deals `amount` combat damage to `to`, a player or the
    /// creature or planeswalker whose record `object` is.
    Strike {
        source: ObjectId,
        to: Subject,
        amount: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        object: Option<ObjectView>,
    },
    /// A streak from `from` lands on `to`: mana on what it pays for, or noncombat damage on
    /// what it hits, whose record `object` is. Mana that stays in a pool is a `count`.
    Streak {
        /// A player, for mana out of their pool. None when the source has no place on the
        /// table.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<Subject>,
        to: Subject,
        stream: Stream,
        amount: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        object: Option<ObjectView>,
    },
    /// A number on the table is now this.
    Count {
        tally: Tally,
    },
    /// A part of the table is now this, and nothing moves.
    Set {
        fact: Fact,
    },
    /// The object is held up to be read; its record has the face shown.
    Showcase {
        object: ObjectView,
    },
    /// The spell or ability is left to be read, or the table, as a game ends, with the player
    /// who lost as its subject and the reason they lost where there is one (Arena's
    /// `Bucket_Avatar.DeathVFX_*` differ by it).
    Dwell {
        subject: Subject,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        loss: Option<LossReason>,
    },
    /// A resolving spell or ability affected a subject. The step's cause names the source.
    Affect {
        subject: Subject,
        tone: AffectTone,
    },
    Announce {
        notice: Notice,
    },
    /// An arrow from `from` to `to` begins or ends. `lane` tells apart arrows that join the
    /// same two things: a spell that targets one player twice has an arrow in lane 0 and
    /// another in lane 1, and the client bends them apart. It is 0 for any other arrow.
    Point {
        span: Span,
        arrow: Arrow,
        from: Subject,
        to: Subject,
        #[serde(default, skip_serializing_if = "is_first")]
        lane: u8,
    },
    /// A mark on `on` begins or ends.
    Mark {
        span: Span,
        mark: Mark,
        on: Subject,
    },
    /// The opponent begins or ends handling cards of a library or hand.
    Lift {
        span: Span,
        handling: CardHandling,
    },
}

impl Act {
    /// The object whose record the step carries, if it carries one.
    pub fn object(&self) -> Option<&ObjectView> {
        match self {
            Act::Fly { object, .. }
            | Act::Appear { object, .. }
            | Act::Flip { object }
            | Act::Tap { object }
            | Act::Showcase { object }
            | Act::Count {
                tally:
                    Tally::Counters { object, .. }
                    | Tally::NamedCounters { object, .. }
                    | Tally::Stats { object }
                    | Tally::Damage { object },
            }
            | Act::Set {
                fact: Fact::Object { object },
            } => Some(object),
            Act::Vanish { object, .. }
            | Act::Strike { object, .. }
            | Act::Streak { object, .. } => object.as_ref(),
            _ => None,
        }
    }

    pub fn object_mut(&mut self) -> Option<&mut ObjectView> {
        match self {
            Act::Fly { object, .. }
            | Act::Appear { object, .. }
            | Act::Flip { object }
            | Act::Tap { object }
            | Act::Showcase { object }
            | Act::Count {
                tally:
                    Tally::Counters { object, .. }
                    | Tally::NamedCounters { object, .. }
                    | Tally::Stats { object }
                    | Tally::Damage { object },
            }
            | Act::Set {
                fact: Fact::Object { object },
            } => Some(object),
            Act::Vanish { object, .. }
            | Act::Strike { object, .. }
            | Act::Streak { object, .. } => object.as_mut(),
            _ => None,
        }
    }

    pub const fn verb(&self) -> Verb {
        match self {
            Act::Fly { .. } => Verb::Fly,
            Act::Appear { .. } => Verb::Appear,
            Act::Vanish { .. } => Verb::Vanish,
            Act::Emerge { .. } => Verb::Emerge,
            Act::Flip { .. } => Verb::Flip,
            Act::Tap { .. } => Verb::Tap,
            Act::Strike { .. } => Verb::Strike,
            Act::Streak { .. } => Verb::Streak,
            Act::Count { .. } => Verb::Count,
            Act::Set { .. } => Verb::Set,
            Act::Showcase { .. } => Verb::Showcase,
            Act::Dwell { .. } => Verb::Dwell,
            Act::Announce { .. } => Verb::Announce,
            Act::Point { .. } => Verb::Point,
            Act::Mark { .. } => Verb::Mark,
            Act::Lift { .. } => Verb::Lift,
            Act::Affect { .. } => Verb::Affect,
        }
    }
}

/// The presentation of an effect on its subject.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AffectTone {
    Helpful,
    Harmful,
    /// A cycling ability begins its draw or search.
    Cycling,
}

/// What a streak is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Stream {
    Mana {
        color: Mana,
    },
    /// Energy between a spell or ability and the player's counter badge.
    Energy,
    Damage,
}

/// A number on the table, at its new value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Tally {
    Life {
        player: Side,
        life: i64,
    },
    /// A player's unspent mana.
    Pool {
        player: Side,
        mana: ManaPool,
    },
    /// The object's counters of one kind, as its record has them.
    Counters {
        counter: Counter,
        object: ObjectView,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        amass: bool,
    },
    /// The object's counters with a player-supplied name.
    NamedCounters {
        name: String,
        object: ObjectView,
    },
    /// A player's named counters, in their view order.
    PlayerCounters {
        player: Side,
        counters: Vec<NamedCounter<i64>>,
    },
    /// The damage marked on the object, without a hit or a source.
    Damage {
        object: ObjectView,
    },
    /// The object's power and toughness.
    Stats {
        object: ObjectView,
    },
}

/// A part of the table that changes with no motion.
// Other `Act` variants already carry an `ObjectView`. Boxing this record
// would add an allocation without shrinking the script's steps.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Fact {
    /// Pause the viewer's presentation to show the faces they saw in a private look.
    SeenCards { look: SeenCards },
    /// A step of the turn began.
    Turn {
        number: u16,
        #[serde(rename = "ownNumber")]
        own_number: u16,
        active: Side,
        step: TurnStep,
    },
    /// An object's record, where no verb shows the change: summoning sickness or marked
    /// damage wearing off, a characteristic an effect changed.
    Object { object: ObjectView },
    /// A library's order, bottom first, after a shuffle. Its cards' records change by steps
    /// of their own. In a shared-deck game `player` is whoever shuffled, and the order is the
    /// shared library's.
    Library { player: Side, order: Vec<ObjectId> },
    /// Retire old slots when a hand entry or shuffle removes knowledge.
    /// The list gives no correspondence to the slots that replace them.
    Forget { slots: Vec<ObjectId> },
    /// A shuffle installs the library's redacted card records in bottom-first order. In a
    /// shared-deck game `player` is whoever shuffled, and the library is the shared one.
    ShuffledLibrary {
        player: Side,
        cards: Vec<ObjectView>,
    },
    /// A spell or ability on the stack as it now is, its targets changed.
    Item { subject: Subject, item: StackItem },
    /// The designations `player` now holds, in the order their view lists them, as an ability
    /// that makes a player the monarch or gives them the initiative resolves. Only one player
    /// holds each of those at a time, so a script sets both players' lists each time one is
    /// taken.
    Designations {
        player: Side,
        designations: Vec<PlayerDesignation>,
    },
}

/// A viewer-only browser that holds playback until acknowledged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenCards {
    pub title: Msg,
    pub done: Msg,
    pub cards: Vec<crate::protocol::SeenCard>,
}

/// What an `announce` says. The stage turns these values into banner or pill text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Notice {
    /// "Your Turn" or "Opponent's Turn".
    Turn { active: Side },
    /// "Scry: 1 top, 1 bottom." In a shared-deck game `player` is whoever scries, and the
    /// library is the shared one.
    Scry { player: Side, top: u32, bottom: u32 },
    /// The number of cards kept on the library and put into the graveyard after a surveil.
    Surveil {
        player: Side,
        top: u32,
        graveyard: u32,
    },
    /// "Top" or "Bottom": the end of their library the opponent chose for a card, beside that
    /// library. Never the viewer's own choice, which they just made.
    TopOrBottom { player: Side, top: bool },
    /// A value (such as a card name) a player chose while resolving a spell or ability, shown
    /// in a pill beside their life total.
    Chosen { player: Side, value: String },
    /// A coin an ability of the permanent in `source` flipped: the card the banner names. The
    /// step's cause is the ability, as it resolves.
    Coin {
        player: Side,
        won: bool,
        source: ObjectId,
    },
    /// "Rolled 14 on a d20": a die a player rolled for a spell's or ability's effect, as
    /// that spell or ability resolves.
    DieRoll { player: Side, sides: u8, result: u8 },
    /// A manual roll. Outcomes are zero-based, with zero meaning heads on a two-sided roll.
    Roll { sides: u32, outcomes: Vec<u32> },
    /// A manual shuffle. A separate `set` carries the library's new order.
    Shuffle,
    /// A manual rewind to the numbered log entry.
    Rewind { to: u32 },
    /// The phase selected on a manual table.
    Phase { phase: TablePhase },
    /// A manual turn began, with the active player's display name.
    TableTurn { name: String },
    /// The table has started this game of the match.
    Game { number: u32 },
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `skip_serializing_if` passes a reference"
)]
fn is_first(lane: &u8) -> bool {
    *lane == 0
}
