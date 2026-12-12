//! The game events a view carries.

use serde::{Deserialize, Serialize};

use super::{Counter, LossReason, Mana, ObjectId, Side, StackItem, Step, TargetRef, Why, ZoneName};
use crate::script::AffectTone;

/// A card face captured when a private look took place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeenCard {
    pub slot: ObjectId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_face: Option<String>,
}

/// One thing that happened (architecture §8.1), by public slot and relative to the viewer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GameEvent {
    /// The object now in `slot` arrived from another zone.
    ZoneChange {
        slot: ObjectId,
        from: ZoneName,
        to: ZoneName,
        reason: Why,
        /// Whether a spell went to the top or the bottom of its owner's library.
        #[serde(rename = "libraryTop", skip_serializing_if = "Option::is_none")]
        library_top: Option<bool>,
        /// Number of identical tokens in this batched zone change (1 for ordinary objects).
        #[serde(default = "super::one_u64", skip_serializing_if = "super::is_one_u64")]
        count: u64,
    },
    Damage {
        source: ObjectId,
        to: TargetRef,
        amount: u64,
        combat: bool,
    },
    Draw {
        player: Side,
        cards: u64,
        /// The public slots drawn, top first. Older recordings carry only the count.
        #[serde(skip_serializing_if = "Option::is_none")]
        slots: Option<Vec<ObjectId>>,
    },
    Scry {
        player: Side,
        top: u32,
        bottom: u32,
    },
    Surveil {
        player: Side,
        top: u32,
        graveyard: u32,
    },
    /// A player put a card on the top or the bottom of their library by their own choice.
    TopOrBottom {
        player: Side,
        top: bool,
    },
    /// A player chose a value (a card name, a color, a creature type, etc.) while applying
    /// an effect.
    ValueChosen {
        player: Side,
        value: String,
    },
    /// A resolving effect chose this permanent or changed its power or toughness.
    PermanentAffected {
        slot: ObjectId,
        controller: Side,
        #[serde(rename = "sourceController")]
        source_controller: Side,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        impact: Option<AffectTone>,
    },
    /// The attachment moved during resolution, including when its new host left in the same view.
    Attached {
        slot: ObjectId,
        host: ObjectId,
    },
    /// In a shared-deck game `player` is whoever shuffles, and the library is the shared one.
    LibraryShuffled {
        player: Side,
    },
    /// A card was put on top after a search and shuffle. Its slot is the new library handle.
    LibraryCardPlacedOnTop {
        player: Side,
        slot: ObjectId,
    },
    /// The card in `slot` was revealed to every player
    /// ([CR 701.20a](https://yawgatog.com/resources/magic-rules/#R70120a)): "To reveal a card,
    /// show that card to all players for a brief time."
    Reveal {
        /// The player whose effect revealed it.
        player: Side,
        slot: ObjectId,
    },
    /// Shown only to the player who looked and anyone controlling their decisions.
    LookedAt {
        card: SeenCard,
        first: bool,
    },
    LifeGain {
        player: Side,
        amount: u64,
    },
    LifeLoss {
        player: Side,
        amount: i64,
    },
    CountersAdded {
        slot: ObjectId,
        counter: Counter,
        amount: u64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        amass: bool,
    },
    /// The player became the monarch or took the initiative, even if they already held it.
    DesignationTaken {
        player: Side,
        designation: super::PlayerDesignation,
    },
    /// The new count of this kind of counter on the player.
    PlayerCounters {
        player: Side,
        name: String,
        count: u64,
    },
    CountersRemoved {
        slot: ObjectId,
        counter: Counter,
        amount: u64,
    },
    Tap {
        slot: ObjectId,
    },
    Untap {
        slot: ObjectId,
    },
    /// Mana added to a player's mana pool
    /// ([CR 106.4](https://yawgatog.com/resources/magic-rules/#R1064)): "When an effect
    /// instructs a player to add mana, that mana goes into a player's mana pool." The UI
    /// shows it flow from its source to the spell or ability it pays for.
    Mana {
        player: Side,
        /// The mana ability's permanent, or the spell or ability that added it, in the slot
        /// it had then: a source sacrificed for mana has left it by the time the view shows.
        source: Option<ObjectId>,
        color: Mana,
        amount: u64,
    },
    /// Mana paid into the named resolving spell or ability.
    ResolutionPayment {
        player: Side,
        item: StackItem,
    },
    /// A Class's level changed as its level ability resolved.
    ClassLevel {
        slot: ObjectId,
        level: u8,
    },
    /// The top ability finished resolving and left the stack.
    AbilityFinished,
    TokensCreated {
        controller: Side,
        tokens: Vec<ObjectId>,
        /// Total number of tokens created, summing stack multiplicities.
        #[serde(default = "super::one_u64", skip_serializing_if = "super::is_one_u64")]
        count: u64,
    },
    Cast {
        slot: ObjectId,
        controller: Side,
        /// The spell as it went on the stack: an opponent's spell that resolves unanswered
        /// is gone from the stack by the next view, which shows its cast and resolution
        /// together.
        item: StackItem,
    },
    /// An ability was activated, or a triggered one with targets put on the stack, as the
    /// stack then showed it.
    Ability {
        item: StackItem,
        /// A loyalty ability's cost: the loyalty counters it added or removed, which the
        /// activation says rather than the counters
        /// ([CR 606.4](https://yawgatog.com/resources/magic-rules/#R6064)): "The cost to activate
        /// a loyalty ability of a permanent is to put on or remove from that permanent a certain
        /// number of loyalty counters, as shown by the loyalty symbol in the ability's cost."
        loyalty: Option<i8>,
    },
    Attack {
        player: Side,
        attackers: Vec<ObjectId>,
    },
    /// `player` declared the creature in `blocker` a blocker of the one in `attacker`
    /// ([CR 509.1a](https://yawgatog.com/resources/magic-rules/#R5091a): "For each of the
    /// chosen creatures, the defending player chooses one creature for it to block"): one
    /// event for each blocker of a declaration.
    Block {
        player: Side,
        blocker: ObjectId,
        attacker: ObjectId,
    },
    StepBegins {
        step: Step,
        active: Side,
    },
    GainControl {
        slot: ObjectId,
        player: Side,
    },
    CoinFlip {
        player: Side,
        won: bool,
        /// The permanent whose ability flipped it.
        source: ObjectId,
    },
    /// `player` rolled a die with `sides` faces, and it came up `result` (see
    /// [CR 706.2](https://yawgatog.com/resources/magic-rules/#R7062)).
    DieRolled {
        player: Side,
        sides: u8,
        result: u8,
        /// The object whose ability rolled it, if any.
        source: Option<ObjectId>,
    },
    Lose {
        player: Side,
    },
    /// `player` left a game of more than two, which goes on without them (see [CR 800.4a]):
    /// "When a player leaves the game, all objects ... owned by that player leave the game".
    ///
    /// [CR 800.4a]: https://yawgatog.com/resources/magic-rules/#R8004a
    LeftGame {
        player: Side,
        cause: LossReason,
    },
    /// A commander dealt `amount` combat damage to `player`, who now has the total
    /// [`super::PlayerState::commander_damage`] says
    /// ([CR 903.10a](https://yawgatog.com/resources/magic-rules/#R90310a)): "A player who's been
    /// dealt 21 or more combat damage by the same commander over the course of the game loses
    /// the game." It follows the [`GameEvent::Damage`] it comes from.
    CommanderDamage {
        player: Side,
        from: ObjectId,
        amount: u64,
    },
    Win {
        player: Side,
    },
    /// `player` ran a combo shortcut, which repeated the loop of `card` `count` times: the
    /// session's word for the iterations whose own events the view leaves out.
    Loop {
        player: Side,
        card: String,
        count: u64,
    },
}
