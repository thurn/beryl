//! The [`Sink`] executed events go to for the UI or a replay, which keeps beside each event
//! what it came from ([`crate::cause`]).
//!
//! Implements: none. Collects executed events for consumers.

use vellum_card::ObjectAbility;

use super::{Event, Tagged};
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
use crate::stack::StackEntry;
use crate::state::Zone;

/// Where executed events go for the UI or a replay (§8.2, step 6). Search leaves it off.
///
/// A recording sink keeps a [`Tag`] beside each event, written from the scope the rules have
/// open ([`Sink::enter`]) and the group ([`Sink::together`]). Tags are no part of an
/// [`Event`], so trigger matching never reads one, and a sink that is off keeps neither: a
/// scope or a group costs it one branch to open and one to close, and an event nothing more
/// than it did.
#[derive(Debug, Default)]
pub struct Sink<L: Layout = Small> {
    pub(super) events: Vec<Event<L>>,
    /// The tag of each event, in step with `events`.
    pub(super) tags: Vec<Tag<L>>,
    pub(super) scopes: Scopes<L>,
    /// Where in `events` the first event of the batch being kept is ([`Sink::push_joined`]).
    pub(super) batch: usize,
    pub(super) on: bool,
    pub(super) automatic_looks: bool,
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
    /// The merged or melded commanders of the batch of moves under way whose owners chose the
    /// command zone instead of a hand or library (see CR 903.9c), each with that hand or
    /// library: the permanent's other cards go there and its commander cards to the command
    /// zone. Kept as `chosen` is, from the choice until the batch has moved.
    pub parted: L::Queue<(L::Slot, Zone), 2>,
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
            automatic_looks: self.automatic_looks,
            work: self.work,
            chance: self.chance.clone(),
            revealed: crate::relayout::bits(self.revealed),
            // Between the engine's calls no run is under way, and no draw is being made.
            asking: Asking::default(),
            chosen: Default::default(),
            copies: Default::default(),
            applied: Default::default(),
            taker: None,
            parted: Default::default(),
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
    pub(super) fn keep(&mut self, e: Event<L>) {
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
