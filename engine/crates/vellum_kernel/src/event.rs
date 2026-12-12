//! Events: what a game action did, as the rules match triggers against it and as the UI or a
//! replay reads it (architecture §8.1, §8.2, decision D10). The [`Sink`] that executed events go
//! to, which keeps beside each what it came from ([`crate::cause`]), is in `sink.rs`. The
//! pipeline that executes an event (replacements, the layer refresh, trigger matching) is the
//! rules', in `vellum_engine`'s `event` module.
//!
//! Implements: none. Defines event records and collects them for consumers.

use vellum_card::{Castings, CounterKind, ManaColor, TurnStep, Zone};

use crate::bitboard::Bitboard;
use crate::cause::{Cause, StackIx, Tag};
use crate::chosen::ChosenValue;
use crate::ids::Seat;
use crate::layout::{Layout, Small};
use crate::object::ObjectRef;
use crate::stack::{StackEntry, TARGETS, Target};

mod kinds;
mod loss;
mod matched;
mod recording;
mod sink;
pub use crate::knowledge::LookedAt;
pub use kinds::{EventKind, Impact, Listens, Reason, ReplacementKind, Replaces};
pub use loss::LossCause;
pub use matched::MatchedEvent;
pub use sink::{SavedScopes, Sink, Work};

/// The player or permanent dealt damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Recipient<L: Layout = Small> {
    Player(Seat),
    Permanent(ObjectRef<L>),
}

/// One thing that happened (architecture §8.1). Simultaneous happenings that rules read as
/// one carry a set: one `TokensCreated` for every token an effect creates, one `Attack` for
/// every attacker declared. Flag writes and cache updates never go through events.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Event<L: Layout = Small> {
    /// An object changed zones; `object` is the new object (see [CR 400.7]).
    ///
    /// [CR 400.7]: https://yawgatog.com/resources/magic-rules/#R4007
    ZoneChange {
        object: ObjectRef<L>,
        from: Zone,
        to: Zone,
        reason: Reason,
        /// A public spell moved to the top (`true`) or bottom (`false`) of its owner's library.
        library_top: Option<bool>,
        /// How many identical tokens moved together as one stacked permanent.
        multiplicity: L::Multiplicity,
    },
    Damage {
        source: ObjectRef<L>,
        to: Recipient<L>,
        amount: L::Count,
        combat: bool,
    },
    Draw {
        player: Seat,
        cards: L::Count,
    },
    /// A public slot taken from the library, in draw order. Kept only for presentation.
    DrawCard {
        slot: L::Slot,
    },
    /// The public result of a scry, without the identities or order of the cards.
    Scry {
        player: Seat,
        top: L::Count,
        bottom: L::Count,
    },
    /// The public result of a surveil, without the identities or order of kept cards.
    Surveil {
        player: Seat,
        top: L::Count,
        graveyard: L::Count,
    },
    /// A player put a card on the top (`top`) or the bottom of their library by their own
    /// choice (see [CR 608.2d]): "the player announces these while applying the effect." The
    /// public result of the choice, without the card's identity.
    ///
    /// [CR 608.2d]: https://yawgatog.com/resources/magic-rules/#R6082d
    TopOrBottom {
        player: Seat,
        top: bool,
    },
    /// A player chose a value (card name, color, creature type) while applying an effect
    /// (see [CR 608.2d](https://yawgatog.com/resources/magic-rules/#R6082d)).
    ValueChosen {
        player: Seat,
        value: ChosenValue<L>,
    },
    /// A resolving effect chose this permanent or changed its stats. The event tag names the cause.
    PermanentAffected {
        object: ObjectRef<L>,
        controller: Seat,
        source_controller: Seat,
        impact: Option<Impact>,
    },
    /// A resolving effect attached a permanent to another object (see [CR 701.3a]): "To attach
    /// an Aura, Equipment, or Fortification to an object or player means to take it from where
    /// it currently is and put it onto that object or player." Kept for presentation.
    ///
    /// [CR 701.3a]: https://yawgatog.com/resources/magic-rules/#R7013a
    Attached {
        slot: L::Slot,
        host: L::Slot,
    },
    LibraryShuffled {
        player: Seat,
    },
    /// A card was shown to all players (see [CR 701.20a](https://yawgatog.com/resources/magic-rules/#R70120a):
    /// "To reveal a card, show that card to all players for a brief time."). Kept for presentation.
    Reveal {
        /// The player whose effect revealed the card.
        player: Seat,
        slot: L::Slot,
        /// The face before a later shuffle can rebind the slot.
        card: L::Card,
        face: vellum_card::FaceIx,
    },
    /// The face an explicit look showed, for presentation by the named viewers only.
    LookedAt(LookedAt<L>),
    LifeGain {
        player: Seat,
        amount: L::Life,
    },
    LifeLoss {
        player: Seat,
        amount: L::Life,
    },
    CountersAdded {
        object: ObjectRef<L>,
        kind: CounterKind,
        amount: L::Count,
        amass: bool,
    },
    /// One kind of counter on a player changed to this total.
    PlayerCounters {
        player: Seat,
        kind: CounterKind,
        count: L::Count,
    },
    CountersRemoved {
        object: ObjectRef<L>,
        kind: CounterKind,
        amount: L::Count,
    },
    Tap {
        object: ObjectRef<L>,
    },
    Untap {
        object: ObjectRef<L>,
    },
    /// Mana was added to a player's mana pool (see [CR 106.4]): "When an effect instructs a player to
    /// add mana, that mana goes into a player's mana pool." For the UI, which shows it flow from
    /// `source` (the mana ability's permanent, or the spell or ability that added it) to what it
    /// pays for.
    ///
    /// [CR 106.4]: https://yawgatog.com/resources/magic-rules/#R1064
    Mana {
        player: Seat,
        source: Option<ObjectRef<L>>,
        color: ManaColor,
        amount: L::Mana,
        /// Whether the mana remembers a restriction on what it may be spent on (see [CR 106.6]):
        /// "Some spells or abilities that produce mana restrict how that mana can be spent".
        /// A scenario's trace records it, so that an oracle can tap the same mana ability.
        ///
        /// [CR 106.6]: https://yawgatog.com/resources/magic-rules/#R1066
        restricted: bool,
    },
    /// Mana spent to activate a tapped mana source, by mana color index (see [CR 605.3a]):
    /// "whenever they are casting a spell or activating an ability that requires a mana payment".
    /// A scenario trace uses this to replay the activation with the same payment.
    ///
    /// [CR 605.3a]: https://yawgatog.com/resources/magic-rules/#R6053a
    ManaTapPayment {
        source: ObjectRef<L>,
        spent: [u32; 6],
    },
    /// Mana paid during resolution (see [CR 608.2g]): "If an effect gives a player the option to pay
    /// mana, they may activate mana abilities". Names the resolving item so its payment can be
    /// shown before it leaves the stack.
    ///
    /// [CR 608.2g]: https://yawgatog.com/resources/magic-rules/#R6082g
    ResolutionPayment {
        player: Seat,
        item: StackEntry<L>,
    },
    /// An ability left the stack at the end of resolution (see [CR 608.2n]): "the ability is removed
    /// from the stack and ceases to exist." Playback needs this boundary even when the next trigger
    /// arrives in the same view.
    ///
    /// [CR 608.2n]: https://yawgatog.com/resources/magic-rules/#R6082n
    AbilityFinished,
    /// A spell or ability arrived on the stack, on top (see [CR 405.2]: "Each time an object is put on
    /// the stack, it's put on top of all objects already there."), as it stood then: a spell or an
    /// activated ability before anything is announced for it (see CR 601.2a and
    /// see CR 602.2a), a triggered ability before its targets are chosen (see CR 603.3d). The
    /// record lets consumers follow the stack through the events ([`StackIx`]).
    ///
    /// [CR 405.2]: https://yawgatog.com/resources/magic-rules/#R4052
    StackArrival {
        entry: StackEntry<L>,
    },
    /// The spell or ability at `entry` left the stack: resolved or failed to (see CR 608.2n and see CR 608.3),
    /// countered (see [CR 701.6a]: "To counter a spell or ability means to cancel it, removing it from
    /// the stack."), removed as a triggered ability with nothing legal to choose (see [CR 603.3d]: "the
    /// ability is simply removed from the stack"), or its card moved elsewhere by an effect. A
    /// spell's card moves in an event of its own, before this one; a resolving spell whose own
    /// effect moved its card leaves only as its resolution ends (see [CR 608.2m]: "If an instant spell,
    /// sorcery spell, or ability that can legally resolve leaves the stack once it starts to
    /// resolve, it will continue to resolve fully."). The entries above it fall by one place. For
    /// whoever follows the stack; no rule acts on it.
    ///
    /// [CR 701.6a]: https://yawgatog.com/resources/magic-rules/#R7016a
    /// [CR 603.3d]: https://yawgatog.com/resources/magic-rules/#R6033d
    /// [CR 608.2m]: https://yawgatog.com/resources/magic-rules/#R6082m
    StackDeparture {
        entry: StackIx,
    },
    /// "Whenever you create one or more tokens" reads this once per event.
    TokensCreated {
        controller: Seat,
        tokens: Bitboard<L::Slot>,
    },
    /// A spell was cast (see [CR 601.2i]), as the stack then showed it, for the UI: an opponent's spell
    /// that resolves unanswered has left the stack by the time anyone looks.
    ///
    /// [CR 601.2i]: https://yawgatog.com/resources/magic-rules/#R6012i
    Cast {
        spell: ObjectRef<L>,
        controller: Seat,
        /// Where the card was before the player put it on the stack (see CR 601.2a).
        from: Zone,
        targets: L::Queue<Target<L>, TARGETS>,
        x: L::Count,
        costs: Castings,
        flashback: bool,
        replicates: L::Count,
    },
    /// An ability was put on the stack, for the UI's log: an activated one as it becomes activated,
    /// its costs paid (see [CR 602.2b]: "The remainder of the process for activating an ability is
    /// identical to the process for casting a spell listed in rules 601.2b-i"), or a triggered one
    /// once its targets are chosen (see [CR 603.3d]), or at once if it has none. The ability as it
    /// stood on the stack then, which it may have left by the time anyone looks.
    ///
    /// [CR 602.2b]: https://yawgatog.com/resources/magic-rules/#R6022b
    /// [CR 603.3d]: https://yawgatog.com/resources/magic-rules/#R6033d
    Ability {
        entry: StackEntry<L>,
    },
    /// A player declared attackers (see [CR 508.1]).
    ///
    /// [CR 508.1]: https://yawgatog.com/resources/magic-rules/#R5081
    Attack {
        player: Seat,
        attackers: Bitboard<L::Slot>,
    },
    /// A creature was declared as a blocker for `attacker` (see [CR 509.1a]: "The defending player
    /// chooses which creatures they control, if any, will block. ... For each of the chosen
    /// creatures, the defending player chooses one creature for it to block"), one event for each
    /// blocker of a declaration, together. For the UI, which draws the block; no rule acts on it
    /// yet, so it is only noted.
    ///
    /// [CR 509.1a]: https://yawgatog.com/resources/magic-rules/#R5091a
    Block {
        player: Seat,
        blocker: ObjectRef<L>,
        attacker: ObjectRef<L>,
    },
    /// A step or phase began (see [CR 500.6]).
    ///
    /// [CR 500.6]: https://yawgatog.com/resources/magic-rules/#R5006
    StepBegins {
        turn: u16,
        step: TurnStep,
        active: Seat,
    },
    /// The remaining steps of this turn changed.
    TurnPlanChanged(crate::TurnChange),
    GainControl {
        object: ObjectRef<L>,
        player: Seat,
    },
    /// A coin flip (see [CR 705.2]): "If the call matches the result, the player wins the flip."
    ///
    /// [CR 705.2]: https://yawgatog.com/resources/magic-rules/#R7052
    CoinFlip {
        player: Seat,
        won: bool,
        /// The object whose ability flipped it.
        source: ObjectRef<L>,
    },
    Lose {
        player: Seat,
        cause: LossCause<L>,
    },
    /// An object became a target of a spell or ability `controller` controls, as the spell was
    /// cast or the ability put on the stack (see [CR 603.2e]): "Some trigger events use the word
    /// 'becomes' ... These trigger only at the time the named event happens". Once for each
    /// object, however many of the spell's or ability's targets it is; `place` is that spell's
    /// or ability's place on the stack, from the bottom. Only trigger matching reads it: the rules raise it in a game whose cards listen to it and keep it from the
    /// sink, whose [`Event::Cast`] and [`Event::Ability`] name the targets.
    ///
    /// [CR 603.2e]: https://yawgatog.com/resources/magic-rules/#R6032e
    Targeted {
        object: ObjectRef<L>,
        controller: Seat,
        spell: Option<ObjectRef<L>>,
        place: L::Index,
    },
    Win {
        player: Seat,
    },
    /// A mutating creature spell `controller` controlled merged with the permanent `object`
    /// as it resolved (see [CR 702.140d]): "An ability that triggers whenever a creature mutates
    /// triggers when a spell merges with a creature as a result of a resolving mutating
    /// creature spell." The merged permanent is the object it was (see CR 731.2c).
    ///
    /// [CR 702.140d]: https://yawgatog.com/resources/magic-rules/#R702140d
    Mutated {
        object: ObjectRef<L>,
        controller: Seat,
    },
    /// The permanent is already face up when abilities check this event.
    TurnedFaceUp {
        object: ObjectRef<L>,
    },
    /// A permanent became a Class level (see CR 717.2a).
    ClassLevel {
        object: ObjectRef<L>,
        level: u8,
    },
    /// `count` is the amount before replacements (see [CR 701.37c]): "The value of X in those
    /// abilities is equal to the value of X as that permanent became monstrous."
    ///
    /// [CR 701.37c]: https://yawgatog.com/resources/magic-rules/#R70137c
    BecomesMonstrous {
        object: ObjectRef<L>,
        count: L::Count,
    },
    /// `player` became the monarch or took the initiative, even if they already held it (see
    /// CR 727.5): [`crate::State::take_designation`].
    DesignationTaken {
        player: Seat,
        designation: vellum_card::PlayerDesignation,
    },
    /// The creatures `sources`, which `controller` controls, dealt combat damage to `player` at
    /// the same time (see CR 510.2): one event for each controller and player, after the
    /// [`Event::Damage`] events of those creatures. Only trigger matching reads it: the rules
    /// raise it in a game whose cards listen to it and keep it from the sink.
    CombatDamageBatch {
        controller: Seat,
        player: Seat,
        sources: Bitboard<L::Slot>,
    },
    /// The previous game ended by restarting. Views start over with the next game.
    GameRestarted,
    /// A searched card was put on top after the shuffle. Its slot is the new library handle.
    LibraryCardPlacedOnTop {
        player: Seat,
        slot: L::Slot,
    },
    /// `blocker` blocks `attacker`: one event per blocking pair once blockers are declared,
    /// ordered by attacker, then blocker. The `first_for_*` flags mark each creature's first
    /// pair, which is the one a "becomes blocked" ability reads, as it "generally triggers only
    /// once each combat for that creature" (see [CR 509.3c]). Only trigger matching reads this
    /// event: the sink gets [`Event::Block`] instead, which names every pair.
    ///
    /// [CR 509.3c]: https://yawgatog.com/resources/magic-rules/#R5093c
    Blocked {
        attacker: ObjectRef<L>,
        blocker: ObjectRef<L>,
        first_for_attacker: bool,
        first_for_blocker: bool,
    },
    /// `player` paid the cost of a cycling ability of `card`, typecycling and landcycling
    /// included (see [CR 702.29a]): "Cycling is an activated ability that functions only while
    /// the card with cycling is in a player's hand." `card` is the discarded card as it now
    /// is, in its graveyard or wherever a replacement put it, and `x` the value of X paid, or
    /// zero for a cost without X: a "when you cycle" trigger reads it even after the cycling
    /// ability is countered. Only trigger matching reads it: the rules raise it in a game whose
    /// cards listen to it and keep it from the sink.
    ///
    /// [CR 702.29a]: https://yawgatog.com/resources/magic-rules/#R70229a
    Cycled {
        player: Seat,
        card: ObjectRef<L>,
        x: L::Count,
    },
    /// `player` committed a crime (see [CR 700.13]): "A player commits a crime as that player
    /// casts a spell, activates an ability, or puts a triggered ability on the stack and that
    /// spell or ability targets at least one opponent; at least one permanent, spell, or
    /// ability an opponent controls; and/or at least one card in an opponent's graveyard."
    /// Only trigger matching reads it: the rules raise it in a game whose cards listen to it and
    /// keep it from the sink.
    ///
    /// [CR 700.13]: https://yawgatog.com/resources/magic-rules/#R70013
    Crime {
        player: Seat,
    },
    /// A copy of a spell, `copy`, was put on the stack under `controller`'s control (see
    /// [CR 707.10]): "To copy a spell, activated ability, or triggered ability means to put a
    /// copy of it onto the stack". Only trigger matching reads it: the rules raise it in a game
    /// whose cards listen to it and keep it from the sink, whose [`Event::StackArrival`] shows
    /// the copy.
    ///
    /// [CR 707.10]: https://yawgatog.com/resources/magic-rules/#R70710
    SpellCopied {
        copy: ObjectRef<L>,
        controller: Seat,
    },
    /// A player left a game that goes on without them, for `cause`, the reason they lost it
    /// (see [CR 800.4a]): "When a player leaves the game, all objects (see rule 109) owned by
    /// that player leave the game". It comes before the moves of what leaves with them. A game
    /// that ends as they lose it has [`Event::Lose`] instead. Appended after the others, so that
    /// adding it renumbered none of them in a hash.
    ///
    /// [CR 800.4a]: https://yawgatog.com/resources/magic-rules/#R8004a
    LeftGame {
        player: Seat,
        cause: LossCause<L>,
    },
    /// The permanent `object` transformed, and the face it now has up is the one abilities
    /// check this event with (see [CR 701.27a]): "To transform a permanent, turn it over so
    /// that its other face is up." Only trigger matching reads it: the rules raise it only in
    /// a game whose cards listen to it (`EventKind::Transformed`). Appended after the others,
    /// so that adding it renumbered none of them in a hash.
    ///
    /// [CR 701.27a]: https://yawgatog.com/resources/magic-rules/#R70127a
    Transformed {
        object: ObjectRef<L>,
    },
    /// The Ring tempted `player` (see [CR 701.54a]): "Each time the Ring tempts you, choose a
    /// creature you control." Raised once they chose their Ring-bearer, or would have with no
    /// creature to choose (see CR 701.54d). Only trigger matching reads it: the rules raise it
    /// only in a game whose cards listen to it (`EventKind::RingTempted`). Appended after the
    /// others, so that adding it renumbered none of them in a hash.
    ///
    /// [CR 701.54a]: https://yawgatog.com/resources/magic-rules/#R70154a
    RingTempted {
        player: Seat,
    },
    /// `player` rolled a die with `sides` faces and it came up `result` (see [CR 706.2]): "After the
    /// roll, the number indicated on the top face of the die before any modifiers is the natural
    /// result." No modifier exists yet, so `result` is the natural result. `source` is the
    /// object whose ability rolled it, if any. No trigger reads it: the log, the protocol and
    /// the session's notice do. Appended after the others, so that adding it renumbered none of
    /// them in a hash.
    ///
    /// [CR 706.2]: https://yawgatog.com/resources/magic-rules/#R7062
    DieRolled {
        player: Seat,
        sides: u8,
        result: u8,
        source: Option<ObjectRef<L>>,
    },
}

impl Copy for Event<Small> {}

/// An event a recording sink kept, with what the rules were doing as it happened.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Tagged<L: Layout = Small> {
    pub event: Event<L>,
    pub tag: Tag<L>,
}
