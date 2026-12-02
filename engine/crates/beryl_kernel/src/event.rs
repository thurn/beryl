//! Events: what a game action did, as the rules match triggers against it and as the UI or a replay
//! reads it (architecture §8.1, §8.2, decision D10), and the [`Sink`] executed events go to, which
//! keeps beside each what it came from ([`crate::cause`]). The pipeline that executes an event
//! (replacements, the layer refresh, trigger matching) is the rules', in `beryl_engine`'s `event`
//! module.
//!
//! Implements: none. Defines event records and collects them for consumers.

use beryl_card::{
    Castings, CounterKind, FaceAbility, FaceIx, ManaColor, ObjectAbility, TurnStep, Zone,
};

use crate::asking::Asking;
use crate::bitboard::Bitboard;
use crate::cause::{Cause, Scopes, StackIx, Tag};
use crate::chance::Chance;
use crate::chosen::ChosenValue;
use crate::copiable::Copiable;
use crate::ids::Seat;
use crate::layout::{Layout, Small};
use crate::object::ObjectRef;
use crate::relayout::Relayout;
use crate::stack::{StackEntry, TARGETS, Target};

mod kinds;
pub use crate::knowledge::LookedAt;
pub use kinds::{EventKind, Impact, Listens, Reason, ReplacementKind, Replaces};

/// The player or permanent dealt damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Recipient<L: Layout = Small> {
    Player(Seat),
    Permanent(ObjectRef<L>),
}

/// Why a player lost the game (see [CR 104.3]): "There are several ways to lose the game."
///
/// [CR 104.3]: https://yawgatog.com/resources/magic-rules/#R1043
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LossCause<L: Layout = Small> {
    /// See [CR 704.5a](https://yawgatog.com/resources/magic-rules/#R7045a): "If a player has 0 or less
    /// life, that player loses the game." What lowered it is in the events before.
    Life,
    /// See [CR 704.5b](https://yawgatog.com/resources/magic-rules/#R7045b): "If a player attempted to
    /// draw a card from a library with no cards in it since the last time state-based actions were
    /// checked, that player loses the game."
    Library,
    /// An effect had their opponent win (see [CR 104.2b]: "An effect may state that a player wins the
    /// game") or had them lose (see [CR 104.3e]: "An effect may state that a player loses the game"):
    /// the ability of `face` of `card` that did, or its spell when `ability` is none, and the
    /// object that had it, if any.
    ///
    /// [CR 104.2b]: https://yawgatog.com/resources/magic-rules/#R1042b
    /// [CR 104.3e]: https://yawgatog.com/resources/magic-rules/#R1043e
    Effect {
        source: Option<ObjectRef<L>>,
        card: L::Card,
        face: FaceIx,
        ability: Option<FaceAbility>,
    },
    /// See [CR 104.3a](https://yawgatog.com/resources/magic-rules/#R1043a): "A player can concede the
    /// game at any time. A player who concedes leaves the game immediately. That player loses the
    /// game."
    Concede,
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
    },
    Damage {
        source: ObjectRef<L>,
        to: Recipient<L>,
        amount: L::Count,
        combat: bool,
    },
    Draw {
        player: Seat,
        cards: u8,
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
        amount: u8,
        /// Whether the mana remembers a restriction on what it may be spent on (see [CR 106.6]):
        /// "Some spells or abilities that produce mana restrict how that mana can be spent".
        /// A scenario's trace records it, so that an oracle can tap the same mana ability.
        ///
        /// [CR 106.6]: https://yawgatog.com/resources/magic-rules/#R1066
        restricted: bool,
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
        x: u8,
        costs: Castings,
        flashback: bool,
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
    /// object, however many of the spell's or ability's targets it is. Only trigger matching
    /// reads it: the rules raise it in a game whose cards listen to it and keep it from the
    /// sink, whose [`Event::Cast`] and [`Event::Ability`] name the targets.
    ///
    /// [CR 603.2e]: https://yawgatog.com/resources/magic-rules/#R6032e
    Targeted {
        object: ObjectRef<L>,
        controller: Seat,
        spell: Option<ObjectRef<L>>,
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
    /// `player` became the monarch or took the initiative, even if they already held it (see
    /// CR 727.5): [`crate::State::take_designation`].
    DesignationTaken {
        player: Seat,
        designation: beryl_card::PlayerDesignation,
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
}

impl Copy for Event<Small> {}

/// An event a recording sink kept, with what the rules were doing as it happened.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Tagged<L: Layout = Small> {
    pub event: Event<L>,
    pub tag: Tag<L>,
}

/// Where executed events go for the UI or a replay (§8.2, step 6). Search leaves it off.
///
/// A recording sink keeps a [`Tag`] beside each event, written from the scope the rules have
/// open ([`Sink::enter`]) and the group ([`Sink::together`]). Tags are no part of an
/// [`Event`], so trigger matching never reads one, and a sink that is off keeps neither: a
/// scope or a group costs it one branch to open and one to close, and an event nothing more
/// than it did.
#[derive(Debug, Default)]
pub struct Sink<L: Layout = Small> {
    events: Vec<Event<L>>,
    /// The tag of each event, in step with `events`.
    tags: Vec<Tag<L>>,
    scopes: Scopes<L>,
    /// Where in `events` the first event of the batch being kept is ([`Sink::push_joined`]).
    batch: usize,
    on: bool,
    /// The work done since the scratch last took the counts: the sink goes everywhere the
    /// engine does it.
    pub work: Work,
    /// The game's chance, lent by the session for the calls that play its game on: what the
    /// knowledge chokepoints and coin flips record or replay ([`crate::chance`]).
    pub chance: Option<Box<Chance>>,
    /// While a paused body runs again, the cards its earlier runs revealed that no player
    /// knew as the resolution began. The run starts from that knowledge, so it reveals them
    /// again; chance counts each as revealed already, once ([`crate::chance`]).
    pub revealed: Bitboard<L::Slot>,
    /// The answers of a run that may pause at a question from any depth of the rules
    /// ([`crate::asking`]).
    pub asking: Asking<L>,
    /// The values the permanents of the batch of moves under way chose as they enter
    /// ([`crate::Memo::Chosen`]), from their choice, made before any of them moves, until
    /// they have entered. Here rather than beside each move, which every zone move would pay
    /// to carry. A fixed list, so that no move allocates (architecture §18): a fifth value in
    /// one batch is [`crate::fixed::Full`].
    pub chosen: L::Queue<(L::Slot, ChosenValue<L>), 4>,
    /// The copiable values the permanents of the batch of moves under way enter as copies of
    /// (see [CR 707.5]): "An object that enters the battlefield 'as a copy' or 'that's a copy' of
    /// another object becomes a copy as it enters the battlefield." Kept as `chosen` is, from
    /// the choice until the permanent's copy effect starts as it arrives.
    ///
    /// [CR 707.5]: https://yawgatog.com/resources/magic-rules/#R7075
    pub copies: L::Queue<(L::Slot, Copiable<L>), 4>,
    /// The replacement effects of permanents that have applied to the draw being made, or to
    /// a draw that replaced it, each as its permanent and its ability, which may be one of a
    /// card under a merged permanent ([`ObjectAbility::Merged`]): a draw
    /// made by their instructions is a modified event, which they do not apply to again
    /// (see [CR 614.5]): "A replacement effect doesn't invoke itself repeatedly; it gets only one
    /// opportunity to affect an event or any modified events that may replace that event."
    /// Empty between draws.
    ///
    /// [CR 614.5]: https://yawgatog.com/resources/magic-rules/#R6145
    pub applied: L::Queue<(ObjectRef<L>, ObjectAbility), 8>,
    /// The player who takes the cards of the batch of moves under way out of a shared library
    /// or graveyard and owns them from then on, where the move is to somewhere other than the
    /// battlefield: the player an instruction names as doing it, or else the controller of the
    /// spell or ability. Set for the length of one batch, as `chosen` is, and read only in a
    /// game whose zones are shared.
    pub taker: Option<Seat>,
}

/// The scopes a sink had open, which [`Sink::save_scopes`] took.
#[derive(Debug)]
pub struct SavedScopes<L: Layout>(Option<Scopes<L>>);

/// Counts of the engine's work below `next` and `apply`, moved into the scratch's
/// `Counts` when they return.
#[derive(Clone, Copy, Debug, Default)]
pub struct Work {
    /// Events executed, kept or not.
    pub events: u64,
    pub layer_recomputes: u64,
    /// Trials of whether one continuous effect depends on another, each applying one to the
    /// layer results and undoing it (see CR 613.8a).
    pub dependency_trials: u64,
    pub solver_runs: u64,
}

impl<L: Layout> Sink<L> {
    /// A sink that drops every event.
    pub fn off() -> Self {
        Self::default()
    }

    /// A sink that keeps every event until drained.
    pub fn recording() -> Self {
        Self {
            on: true,
            ..Self::default()
        }
    }

    /// Lends the sink the game's chance, or with none takes it back: from then on the calls
    /// given this sink record each random event's outcome, or replay a record
    /// ([`crate::chance`]).
    pub fn set_chance(&mut self, chance: Option<Chance>) {
        self.chance = chance.map(Box::new);
    }

    /// Takes back the chance lent to the sink, if any.
    pub fn take_chance(&mut self) -> Option<Chance> {
        self.chance.take().map(|c| *c)
    }

    /// The events since the last drain, oldest first, without their tags.
    pub fn drain(&mut self) -> std::vec::Drain<'_, Event<L>> {
        self.tags.clear();
        self.events.drain(..)
    }

    /// The events since the last drain, oldest first, each with its tag.
    pub fn drain_tagged(&mut self) -> impl Iterator<Item = Tagged<L>> + '_ {
        self.take_from(0)
    }

    pub fn events(&self) -> &[Event<L>] {
        &self.events
    }

    /// The tag of each of [`Sink::events`], in step with them.
    pub fn tags(&self) -> &[Tag<L>] {
        &self.tags
    }

    /// How many events it holds.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Takes the events after the first `len`, those of a body run replayed (§7.3), with
    /// their tags.
    pub fn take_from(&mut self, len: usize) -> impl Iterator<Item = Tagged<L>> + '_ {
        let tags = self.tags.drain(len..);
        let events = self.events.drain(len..);
        events.zip(tags).map(|(event, tag)| Tagged { event, tag })
    }

    /// Drops the events after the first `len`, and their tags: those of a body run discarded
    /// (§7.3), or of a game run on until a capacity of its layout ran out, to be run again in
    /// a wider one.
    pub fn truncate(&mut self, len: usize) {
        self.events.truncate(len);
        self.tags.truncate(len);
    }

    /// The same events and tags in layout `M`, recorded or not as this sink records them. No
    /// scope is open between the engine's calls, and a game run on until a capacity ran out
    /// left its own behind, so the new sink starts with none.
    pub fn relayout<M: Layout>(&self) -> Sink<M> {
        Sink {
            events: self.events.iter().map(Relayout::relayout).collect(),
            tags: self.tags.iter().map(Relayout::relayout).collect(),
            scopes: Scopes::default(),
            batch: self.batch,
            on: self.on,
            work: self.work,
            chance: self.chance.clone(),
            revealed: crate::relayout::bits(self.revealed),
            // Between the engine's calls no run is under way, and no draw is being made.
            asking: Asking::default(),
            chosen: Default::default(),
            copies: Default::default(),
            applied: Default::default(),
            taker: None,
        }
    }

    /// Opens a scope: until [`Sink::leave`], the events kept are tagged with `cause`, which
    /// is given the spell or ability the scope around this one names, if any. Scopes nest,
    /// and with none open the cause is [`Cause::Rules`]. A sink that is off never asks for
    /// the cause.
    #[inline]
    pub fn enter(&mut self, cause: impl FnOnce(Option<StackIx>) -> Cause<L>) {
        if self.on {
            self.open(cause(self.scopes.entry()));
        }
    }

    /// Opens the scope of `player`'s own action, about the spell or ability the scope around
    /// it names: a cost paid as that one resolves.
    #[inline]
    pub fn enter_action(&mut self, player: Seat) {
        self.enter(|entry| Cause::Player { player, entry });
    }

    /// Opens the scope of an effect of an ability of `source` that is not on the stack,
    /// about the spell or ability the scope around it names.
    #[inline]
    pub fn enter_source(&mut self, source: impl FnOnce() -> ObjectRef<L>) {
        self.enter(|entry| Cause::Object {
            source: source(),
            entry,
        });
    }

    /// Opens the scope of the resolution of the spell or ability the state has just taken off the
    /// top of its stack, which then holds `below` entries (see [CR 608.1]). The entry keeps its place
    /// until [`Sink::resolved`] says it left.
    ///
    /// [CR 608.1]: https://yawgatog.com/resources/magic-rules/#R6081
    #[inline]
    pub fn enter_resolution(&mut self, below: impl FnOnce() -> usize) {
        if self.on {
            self.open_resolution(below());
        }
    }

    #[cold]
    #[inline(never)]
    fn open(&mut self, cause: Cause<L>) {
        self.scopes.enter(cause);
    }

    #[cold]
    #[inline(never)]
    fn open_resolution(&mut self, below: usize) {
        self.scopes.resolve(below);
    }

    #[cold]
    #[inline(never)]
    fn close(&mut self) {
        self.scopes.leave();
    }

    /// Closes the innermost scope.
    #[inline]
    pub fn leave(&mut self) {
        if self.on {
            self.close();
        }
    }

    /// Opens a group: the events kept until [`Sink::apart`] happened as one event of the
    /// rules ([`Tag::together`]). A group opened inside another is part of it.
    #[inline]
    pub fn together(&mut self) {
        if self.on {
            self.join();
        }
    }

    /// Closes the group [`Sink::together`] opened.
    #[inline]
    pub fn apart(&mut self) {
        if self.on {
            self.part();
        }
    }

    /// Opens a group as [`Sink::together`] does, of which the event kept last is part: what the
    /// rules do "immediately after" an event, with nothing between (see [CR 610.3]).
    ///
    /// [CR 610.3]: https://yawgatog.com/resources/magic-rules/#R6103
    #[inline]
    pub fn together_with_last(&mut self) {
        if self.on {
            self.rejoin();
        }
    }

    #[cold]
    #[inline(never)]
    fn join(&mut self) {
        self.scopes.together(false);
    }

    #[cold]
    #[inline(never)]
    fn rejoin(&mut self) {
        self.scopes.together(!self.events.is_empty());
    }

    #[cold]
    #[inline(never)]
    fn part(&mut self) {
        self.scopes.apart();
    }

    /// Whether it keeps events: what only a recording sink is told may be left unread
    /// otherwise.
    #[inline]
    pub fn records(&self) -> bool {
        self.on
    }

    /// Whether a note would be recorded as the direct effect of a spell or ability on the stack.
    #[inline]
    pub fn records_resolution(&self) -> bool {
        self.records() && matches!(self.scopes.cause(), Cause::Effect { .. })
    }

    /// Whether no scope or group is open, as between the engine's calls.
    pub fn is_idle(&self) -> bool {
        self.scopes.is_empty()
    }

    /// The scopes and groups open now, for a run that may stop at a question from any depth
    /// ([`crate::asking`]) to come back to with [`Sink::restore_scopes`]: a stopped run
    /// leaves open the scopes it entered on its way down. A sink that is off has none.
    pub fn save_scopes(&self) -> SavedScopes<L> {
        SavedScopes(self.on.then(|| self.scopes.clone()))
    }

    /// Closes every scope and group opened since `saved` was taken.
    pub fn restore_scopes(&mut self, saved: SavedScopes<L>) {
        if let SavedScopes(Some(scopes)) = saved {
            self.scopes = scopes;
        }
    }

    /// Notes that the entry now on top of the stack, which `entry` gives, arrived there.
    #[inline]
    pub fn arrived(&mut self, entry: impl FnOnce() -> StackEntry<L>) {
        if self.on {
            self.keep(Event::StackArrival { entry: entry() });
        }
    }

    /// Notes that the entry the state has just taken from `index` of its stack left it.
    #[inline]
    pub fn departed(&mut self, index: impl FnOnce() -> usize) {
        if self.on {
            let entry = self.scopes.place(index());
            self.depart(entry);
        }
    }

    /// Notes that the spell or ability that is resolving left the stack, as the last part of its
    /// resolution (see [CR 608.2n]: "As the final part of an ability's resolution, the ability is
    /// removed from the stack and ceases to exist.").
    ///
    /// [CR 608.2n]: https://yawgatog.com/resources/magic-rules/#R6082n
    #[inline]
    pub fn resolved(&mut self) {
        if self.on
            && let Some(entry) = self.scopes.resolving()
        {
            self.depart(entry);
        }
    }

    #[cold]
    #[inline(never)]
    fn depart(&mut self, entry: StackIx) {
        self.keep(Event::StackDeparture { entry });
        self.scopes.departed(entry);
    }

    /// Out of line, so that a sink that is off pays for a kept event only the branch around
    /// the call: the callers stay as small as when there was no tag to write.
    #[cold]
    #[inline(never)]
    fn keep(&mut self, e: Event<L>) {
        self.events.push(e);
        let tag = self.scopes.tag();
        self.tags.push(tag);
    }

    /// Keeps an event of a batch: its first, or with `joined` one after, which is then of
    /// the first's group with whatever was kept between them, as a card the move revealed.
    #[cold]
    #[inline(never)]
    fn keep_batched(&mut self, e: Event<L>, joined: bool) {
        let at = self.events.len();
        self.keep(e);
        if joined {
            // A sink drained or cut since the first has no first to join.
            let first = self.batch.min(at);
            for tag in &mut self.tags[first + 1..] {
                tag.together = true;
            }
        } else {
            self.batch = at;
        }
    }

    /// Keeps an event only the UI reads, which no rule acts on and so counts as no work of
    /// the pipeline's: search pays one branch for it.
    pub fn note(&mut self, e: Event<L>) {
        if self.on {
            self.keep(e);
        }
    }

    /// Keeps an event as [`Sink::note`] does, as the effect of an ability of `source` that is
    /// not on the stack ([`Cause::Object`]), about the spell or ability the open scope names:
    /// the one event of a scope, without opening it.
    pub fn note_from(&mut self, source: Option<ObjectRef<L>>, e: Event<L>) {
        if self.on {
            self.keep_from(source, e);
        }
    }

    #[cold]
    #[inline(never)]
    fn keep_from(&mut self, source: Option<ObjectRef<L>>, e: Event<L>) {
        if let Some(source) = source {
            self.scopes.enter(Cause::Object {
                source,
                entry: self.scopes.entry(),
            });
            self.keep(e);
            self.scopes.leave();
        } else {
            self.keep(e);
        }
    }

    pub fn push(&mut self, e: Event<L>) {
        self.work.events += 1;
        if self.on {
            self.keep(e);
        }
    }

    /// [`Sink::push`], for an event of a batch: its first, or with `joined` one after it,
    /// which happened as one event of the rules with the first ([`Tag::together`]). It
    /// costs a sink that is off no branch a push does not, and it never asks `joined`.
    #[inline]
    pub fn push_joined(&mut self, e: Event<L>, joined: impl FnOnce() -> bool) {
        self.work.events += 1;
        if self.on {
            self.keep_batched(e, joined());
        }
    }
}
