//! `Layout`: how a [`State`] stores its objects and queues (architecture §4.1).
//!
//! The engine is generic over the layout and resolves it at compile time, so no hot path asks
//! which one it runs on. [`Small`] is the fixed-capacity layout search runs on: one flat
//! `Copy` value, copied with one `memcpy` (decisions D3 and D4). [`Large`] grows its queues
//! instead, so a game that outgrows `Small` goes on in it ([`State::widen`]).
//!
//! Implements: none. Defines the capacities and storage types of the game state.

use std::fmt::Debug;
use std::hash::Hash;
use std::ops::{Index, IndexMut};

use crate::bitboard::Bitboard;
use crate::copiable::additions::{Addition, AdditionList};
use crate::fixed::{Fixed, Full};
use crate::ids::{CardId, CardIx, LargeCardIx, LargeSlot, Seat, Slot, SlotId};
use crate::object::Object;
use crate::relayout::Relayout;
use crate::stacks::{Batch, StackCount, StackedSet, TokenMultiplicity, TriggerBatch};
use crate::state::State;
use crate::subgame::{CompletedTurns, LargeOuter, OuterGame};

mod numbers;
mod piles;
mod targets;
#[cfg(test)]
mod tests;

pub use crate::seating::{LargeSeating, Seating};
pub use numbers::{LifeNumber, Number, SignedNumber, UnsignedNumber};
pub use piles::{LargePiles, Piles, SmallPiles};
pub use targets::TargetRow;

/// The cards of a library being dealt or shuffled, with room for a shared deck
/// ([`SlotId::SHARED_DECK_SLOTS`] in [`Small`]).
pub type PileCards<L> = <L as Layout>::Queue<<L as Layout>::Card, { Slot::SHARED_DECK_SLOTS }>;

/// What a layout's arrays and queues hold: in [`Small`], always `Copy` values; in [`Large`],
/// values that may hold queues of their own.
pub trait Item: Clone + Debug + Eq + Hash + Send + Sync {}

impl<T: Clone + Debug + Eq + Hash + Send + Sync> Item for T {}

/// An ordered list of items, as [`Fixed`]. A push may fail with [`Full`], which the engine
/// turns into a stall.
pub trait Queue<T: Item>: Clone + Debug + Default + Eq + Hash + Send + Sync {
    /// The most items it holds, or `usize::MAX` for one that grows.
    const CAPACITY: usize;

    fn as_slice(&self) -> &[T];
    fn as_mut_slice(&mut self) -> &mut [T];
    fn push(&mut self, item: T) -> Result<(), Full>;

    /// Pushes onto a list that cannot be full, by an argument the caller's comment makes.
    /// A debug build checks the argument and panics on a wrong one, so the scenarios and
    /// `just fuzz` trip on it. A list with no such argument propagates [`Full`]: rules code
    /// never throws a failed push away (the `discarded-push` check).
    #[inline]
    #[track_caller]
    fn push_bounded(&mut self, item: T) {
        let pushed = self.push(item);
        debug_assert!(pushed.is_ok(), "a list argued never to fill is full");
    }

    /// Pushes if there is room, and says whether there was: for a list a heuristic samples,
    /// where what does not fit is not considered. Never for what a rule reads.
    #[inline]
    fn push_if_room(&mut self, item: T) -> bool {
        self.push(item).is_ok()
    }

    /// Inserts at `index`, shifting later items up.
    fn insert(&mut self, index: usize, item: T) -> Result<(), Full>;
    fn pop(&mut self) -> Option<T>;
    /// Removes the item at `index`, keeping the order of the rest.
    fn remove(&mut self, index: usize) -> T;
    fn clear(&mut self);
    /// Keeps only the items for which `keep` returns true, in order.
    fn retain(&mut self, keep: impl FnMut(&T) -> bool);

    #[inline]
    fn len(&self) -> usize {
        self.as_slice().len()
    }

    #[inline]
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    fn iter(&self) -> std::slice::Iter<'_, T> {
        self.as_slice().iter()
    }

    #[inline]
    fn position(&self, item: T) -> Option<usize> {
        self.iter().position(|x| *x == item)
    }
}

/// A table with one entry per index, as `[T; N]`.
pub trait Table<T: Item>:
    Clone + Debug + Eq + Hash + Send + Sync + Index<usize, Output = T> + IndexMut<usize>
{
    /// A table whose entry at each index is `f` of it.
    fn from_fn(f: impl FnMut(usize) -> T) -> Self;

    /// A table whose every entry is `item`.
    #[inline]
    fn filled(item: T) -> Self {
        Self::from_fn(|_| item.clone())
    }

    fn as_slice(&self) -> &[T];
    fn as_mut_slice(&mut self) -> &mut [T];

    #[inline]
    fn iter(&self) -> std::slice::Iter<'_, T> {
        self.as_slice().iter()
    }
}

/// A family of types with one member for each layout, such as "a function over a state of
/// this layout". Static data that holds a value per layout, since it can hold only concrete
/// types, names its family so [`Layout::of`] can hand a generic caller its own.
pub trait PerLayout {
    /// The family's member for layout `L`.
    type Of<L: Layout>;
}

/// `i` as the layout's [`Layout::Index`].
///
/// # Panics
///
/// If the layout's index cannot name `i`: never for an index into one of its queues.
#[inline]
pub fn index<L: Layout>(i: usize) -> L::Index {
    L::Index::try_from(i).unwrap_or_else(|_| panic!("index {i} past the layout's"))
}

/// One value for each player of a game in layout `L`, indexed by [`Seat::index`]
/// ([`Layout::PerPlayer`]).
pub type PerPlayer<L, T> = <L as Layout>::PerPlayer<T>;

/// A storage layout for [`State`]: the types of its slots, tables and queues. `N` is the
/// capacity a fixed layout gives the table or queue.
///
/// What a layout sets, and nothing outside it assumes:
///
/// - how many players a game has ([`SlotId::PLAYERS`] of its slots, the length of its
///   [`Layout::PerPlayer`]);
/// - how many cards a deck may have, and so a library and a graveyard
///   ([`SlotId::DECK_SLOTS`], the capacity of its [`Layout::Deck`], or
///   [`SlotId::SHARED_DECK_SLOTS`] for a shared deck, which its [`Layout::Piles`] holds);
/// - how many objects occupy the shared pool at once (its [`Layout::TOKEN_POOL`]);
/// - how many objects a game holds ([`SlotId::COUNT`]) and how long each queue grows;
/// - how many distinct cards a game contains, tokens and emblems among them
///   ([`CardId::COUNT`] of its [`Layout::Card`]).
///
/// A game too large for a layout is refused where a state of it is made, with a [`Misfit`]
/// ([`State::deal`], [`State::try_relayout`]).
///
/// [`Misfit`]: crate::Misfit
pub trait Layout: Copy + Debug + Default + Eq + Hash + Send + Sync + 'static {
    /// The object slots: how many objects a game holds, and how they are dealt among the
    /// players' decks and the pool ([`SlotId`]).
    type Slot: SlotId;
    /// A card's index in the game table, as the state stores it for an object, a spell or
    /// ability, an effect or an emblem: how many distinct cards a game contains
    /// ([`CardId`]).
    type Card: CardId;
    /// An index into a queue or a decision's options, as the state stores it: in a choice
    /// record or an [`Opt::Trigger`](crate::decision::Opt::Trigger).
    type Index: Item + Copy + Default + Ord + Into<usize> + Into<u16> + TryFrom<usize>;
    /// A sentinel outside the range of battlefield positions.
    const OFF_BATTLEFIELD: Self::Index;
    /// Power and toughness of a permanent (`i8` in [`Small`], `i64` in [`Large`]).
    type Pt: SignedNumber;
    /// Counter counts, marked damage and per-turn tracker counts (`u8` in [`Small`], `u64` in
    /// [`Large`]).
    type Count: UnsignedNumber;
    /// Unspent mana of one kind in a player's mana pool (`u8` in [`Small`], `u64` in [`Large`]).
    type Mana: UnsignedNumber + vellum_card::mana::SymbolCount;
    /// Scratch counts of mana across the pool and all available sources, by payment kind.
    type ManaSupply: Number + From<u16> + From<u8>;
    /// A player's life total (`i16` in [`Small`], `i64` in [`Large`]).
    type Life: LifeNumber;
    type Queue<T: Item + Default, const N: usize>: Queue<T>;
    /// A row indexed by target place, inline in `Small` and grown on demand in `Large`.
    type TargetRow<T: Item + Copy + Default, const N: usize>: TargetRow<T>;
    type Table<T: Item, const N: usize>: Table<T>;
    /// A list as long as a deck may be ([`SlotId::DECK_SLOTS`]).
    type Deck<T: Item + Default>: Queue<T>;
    /// The libraries, or the graveyards, of a game: one list for each player, or the one both
    /// players share ([`Piles`]).
    type Piles: Piles<Self::Slot>;
    /// One value for each player, indexed by [`Seat::index`]: as many entries as
    /// [`SlotId::PLAYERS`]. A seat nobody sits in keeps its entry's starting value.
    type PerPlayer<T: Item>: Table<T>;
    /// Who was dealt into the game and who has left it ([`Seating`]): nothing in [`Small`],
    /// whose two players are always seated and never leave, since a game of two ends when
    /// either one leaves.
    type Seating: Seating;
    /// The abilities of a face a permanent has lost ([`crate::object::Derived::lost`]): how
    /// many of a face's abilities an effect can remove one by one.
    type AbilityMask: crate::object::AbilityMask;
    /// The attackers a creature blocks, kept inline where search copies a state.
    type BlockList: crate::object::BlockList<Self::Slot>;
    /// The copy exceptions an object's copiable values carry ([`crate::query::Copiable`]):
    /// how many copies of copies, each made with an exception, a game can hold.
    type Additions: AdditionList<Self::Card>;

    /// The slots of the shared pool, after every deck's
    /// ([`SlotId::pool`]).
    const TOKEN_POOL: Bitboard<Self::Slot>;

    /// The suspended game, which only Large can hold.
    type Outer: OuterGame<Self>;
    /// Turns completed in subgames that have already ended.
    type SubgameTurns: CompletedTurns;
    /// The mana spent on an activated ability's X, which only Large can hold
    /// ([`crate::state::SpentMana`]).
    type Spent: crate::state::SpentMana;
    /// How many identical tokens a single slot represents, which only Large can hold above 1.
    type Multiplicity: TokenMultiplicity;
    /// Bitset of slots whose multiplicity is greater than 1, which only Large keeps.
    type StackedMask: StackedSet<Self::Slot>;
    /// Batch count and per-member flag for identical triggers/stack entries, only in Large.
    type Batch: TriggerBatch;
    /// The command zone and the commanders of a Commander game, only in Large
    /// ([`crate::command_zone`]).
    type Command: crate::command_zone::CommandStore<Self>;

    /// Converts a floating mana count to this layout's supply count, saturating at
    /// `ManaSupply::MAX` in [`Large`].
    #[inline]
    fn mana_supply(amount: Self::Mana) -> Self::ManaSupply {
        Self::ManaSupply::saturating_from_i64(amount.to_i64())
    }

    /// A copy of `state`: for [`Small`], one `memcpy`.
    fn clone_state(state: &State<Self>) -> State<Self>;

    /// Copies an object and its combat relations using this layout's storage.
    fn clone_object(object: &Object<Self>) -> Object<Self>;

    /// Of a value written once for each layout, this layout's: how code generic over the
    /// layout reads static data, which holds one concrete value per layout.
    fn of<F: PerLayout>(small: F::Of<Small>, large: F::Of<Large>) -> F::Of<Self>;
}

/// Today's layout: [`Fixed`] queues and arrays, so a [`State<Small>`] is `Copy` and about
/// 20 KiB. Search and rollouts run on it.
///
/// It is two players with 100 slots a deck, which holds every two-player constructed deck the
/// app offers and a two-player Commander deck, and 55 slots in the shared pool. A game between larger
/// decks is refused here and dealt in [`Large`] ([`State::deal`]), and so is one whose table
/// has more than the 255 distinct cards a one-byte [`CardIx`] numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Small;

impl Layout for Small {
    type Slot = Slot;
    type Card = CardIx;
    type Index = u8;
    const OFF_BATTLEFIELD: u8 = u8::MAX;
    type Pt = i8;
    type Count = u8;
    type Mana = u8;
    type ManaSupply = u16;
    type Life = i16;
    type Queue<T: Item + Default, const N: usize> = Fixed<T, N>;
    type TargetRow<T: Item + Copy + Default, const N: usize> = [T; N];
    type Table<T: Item, const N: usize> = [T; N];
    type Deck<T: Item + Default> = Fixed<T, { Slot::DECK_SLOTS }>;
    type Piles = SmallPiles;
    type PerPlayer<T: Item> = [T; Slot::PLAYERS];
    type Seating = ();
    type AbilityMask = u16;
    type BlockList = [Option<Slot>; 3];
    type Additions = [Option<Addition<CardIx>>; 3];
    type Outer = ();
    type SubgameTurns = ();
    type Spent = ();
    type Multiplicity = ();
    type StackedMask = ();
    type Batch = ();
    type Command = ();

    const TOKEN_POOL: Bitboard = {
        let mut words = [0; 4];
        let mut slot = Slot::POOL;
        while slot < Slot::COUNT {
            words[slot / 64] |= 1 << (slot % 64);
            slot += 1;
        }
        Bitboard(words)
    };

    #[inline]
    fn clone_state(state: &State<Self>) -> State<Self> {
        *state
    }

    #[inline]
    fn clone_object(object: &Object<Self>) -> Object<Self> {
        *object
    }

    #[inline]
    fn of<F: PerLayout>(small: F::Of<Small>, _large: F::Of<Large>) -> F::Of<Small> {
        small
    }
}

/// The layout a game outgrowing [`Small`] goes on in, and the one a game too large for
/// `Small` begins in: its queues are `Vec`s, whose push never fails, and its tables have an
/// entry for every slot, so the battlefield can hold every object. It seats up to
/// [`Seat::MAX`] players, has eight times [`Small`]'s slots ([`LargeSlot`]), and its indices
/// are `u16`, so a decision may offer more options than a `Small` choice record could name. A
/// [`State<Large>`] is `Clone`, not `Copy`.
///
/// A deck may have 256 cards. No rule sets that
/// (see [CR 100.5](https://yawgatog.com/resources/magic-rules/#R1005): "There is no maximum deck
/// size for non-Commander decks."); it is the share of the 2,048 slots each of the six decks
/// is given, which leaves 512 for the shared pool, more than nine times `Small`'s
/// 55. Its game table may hold 65,535 distinct cards, tokens and emblems: what the two
/// bytes of a [`LargeCardIx`] number, which is room for a table over a whole card pool and
/// not only two decks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Large;

impl Layout for Large {
    type Slot = LargeSlot;
    type Card = LargeCardIx;
    type Index = u16;
    const OFF_BATTLEFIELD: u16 = u16::MAX;
    type Pt = i64;
    type Count = u64;
    type Mana = u64;
    type ManaSupply = i64;
    type Life = i64;
    type Queue<T: Item + Default, const N: usize> = Vec<T>;
    type TargetRow<T: Item + Copy + Default, const N: usize> = Vec<T>;
    type Table<T: Item, const N: usize> = PerSlot<T>;
    type Deck<T: Item + Default> = Vec<T>;
    type Piles = LargePiles;
    type PerPlayer<T: Item> = [T; Seat::MAX];
    type Seating = LargeSeating;
    type AbilityMask = u128;
    type BlockList = Vec<LargeSlot>;
    type Additions = [Option<Addition<LargeCardIx>>; 8];
    type Outer = LargeOuter;
    type SubgameTurns = u16;
    type Spent = crate::state::Spent;
    type Multiplicity = StackCount;
    type StackedMask = Bitboard<LargeSlot>;
    type Batch = Batch;
    type Command = crate::command_zone::Lazy<Large>;

    const TOKEN_POOL: Bitboard<LargeSlot> = {
        const WORDS: usize = LargeSlot::COUNT / 64;
        assert!(LargeSlot::POOL.is_multiple_of(64) && LargeSlot::COUNT.is_multiple_of(64));
        let mut words = [0; WORDS];
        let mut word = LargeSlot::POOL / 64;
        while word < WORDS {
            words[word] = !0;
            word += 1;
        }
        Bitboard(words)
    };

    fn clone_state(state: &State<Self>) -> State<Self> {
        let State {
            objects,
            battlefield,
            derived,
            listening,
            replacing,
            layer_inputs,
            static_rules,
            zones,
            players,
            turn,
            stack,
            stack_damage,
            captured_words,
            triggers,
            delayed,
            carried_objects,
            last_known,
            departed_spells,
            effects,
            keyed,
            phased_out,
            memos,
            counters,
            player_counters,
            player_marks,
            trackers,
            pending,
            knowledge,
            rng,
            repeats,
            states_due,
            profile,
            budgets,
            flags,
            outcome,
            elsewhere,
            grants,
            sideboard_taken,
            turn_plan,
            outer,
            subgame_turns,
            restarted_turns,
            stacked,
            seating,
            command,
        } = state;
        State {
            objects: objects.clone(),
            battlefield: battlefield.clone(),
            derived: derived.clone(),
            listening: *listening,
            replacing: *replacing,
            layer_inputs: *layer_inputs,
            static_rules: *static_rules,
            zones: zones.clone(),
            players: players.clone(),
            turn: *turn,
            stack: stack.clone(),
            stack_damage: stack_damage.clone(),
            captured_words: captured_words.clone(),
            triggers: triggers.clone(),
            delayed: delayed.clone(),
            carried_objects: carried_objects.clone(),
            last_known: last_known.clone(),
            departed_spells: departed_spells.clone(),
            effects: effects.clone(),
            keyed: *keyed,
            phased_out: *phased_out,
            memos: memos.clone(),
            counters: counters.clone(),
            player_counters: player_counters.clone(),
            player_marks: player_marks.clone(),
            trackers: trackers.clone(),
            pending: pending.clone(),
            knowledge: *knowledge,
            rng: *rng,
            repeats: *repeats,
            states_due: *states_due,
            profile: *profile,
            budgets: *budgets,
            flags: *flags,
            outcome: *outcome,
            elsewhere: elsewhere.clone(),
            grants: grants.clone(),
            sideboard_taken: sideboard_taken.clone(),
            turn_plan: turn_plan.clone(),
            outer: outer.clone(),
            subgame_turns: *subgame_turns,
            restarted_turns: *restarted_turns,
            stacked: *stacked,
            seating: *seating,
            command: command.clone(),
        }
    }

    #[inline]
    fn clone_object(object: &Object<Self>) -> Object<Self> {
        Object {
            combat: object.combat.clone(),
            ..*object
        }
    }

    #[inline]
    fn of<F: PerLayout>(_small: F::Of<Small>, large: F::Of<Large>) -> F::Of<Large> {
        large
    }
}

impl State<Small> {
    /// This game in the [`Large`] layout, losslessly ([`Relayout`]): every slot keeps its
    /// place and object, every queue its order, every player their knowledge, and the random
    /// streams their place, so the game goes on exactly as it would have, past where `Small`
    /// runs out.
    pub fn widen(&self) -> State<Large> {
        self.relayout()
    }
}

impl State<Large> {
    /// The name of the first unequal field when comparing games across layouts, after
    /// widening the small state. Every field is compared, so this is state equality, but for
    /// the waiting triggers: widening merges identical ones into one batched entry, while a
    /// game whose table has no batches keeps each apart
    /// ([`crate::GameTable::without_batches`]). Both sides' triggers are merged the same way
    /// before they are compared.
    #[doc(hidden)]
    pub fn first_difference(&self, other: &Self) -> Option<&'static str> {
        if crate::relayout::merged_triggers::<Large, 64>(&self.triggers)
            != crate::relayout::merged_triggers::<Large, 64>(&other.triggers)
        {
            return Some("triggers");
        }
        macro_rules! compare {
            ($($field:ident),+ $(,)?) => {
                let Self { triggers: _, $($field),+ } = self;
                $(
                    if $field != &other.$field {
                        return Some(stringify!($field));
                    }
                )+
            };
        }

        compare!(
            turn,
            players,
            budgets,
            listening,
            replacing,
            outcome,
            profile,
            flags,
            layer_inputs,
            static_rules,
            battlefield,
            rng,
            repeats,
            states_due,
            knowledge,
            keyed,
            phased_out,
            trackers,
            zones,
            pending,
            objects,
            derived,
            stack,
            stack_damage,
            captured_words,
            delayed,
            carried_objects,
            last_known,
            departed_spells,
            effects,
            memos,
            counters,
            player_counters,
            player_marks,
            elsewhere,
            grants,
            sideboard_taken,
            turn_plan,
            outer,
            subgame_turns,
            restarted_turns,
            stacked,
            seating,
            command,
        );
        None
    }
}

impl<T: Item + Default, const N: usize> Queue<T> for Fixed<T, N> {
    const CAPACITY: usize = N;

    #[inline]
    fn as_slice(&self) -> &[T] {
        Fixed::as_slice(self)
    }

    #[inline]
    fn as_mut_slice(&mut self) -> &mut [T] {
        Fixed::as_mut_slice(self)
    }

    #[inline]
    fn push(&mut self, item: T) -> Result<(), Full> {
        Fixed::push(self, item)
    }

    #[inline]
    fn insert(&mut self, index: usize, item: T) -> Result<(), Full> {
        Fixed::insert(self, index, item)
    }

    #[inline]
    fn pop(&mut self) -> Option<T> {
        Fixed::pop(self)
    }

    #[inline]
    fn remove(&mut self, index: usize) -> T {
        Fixed::remove(self, index)
    }

    #[inline]
    fn clear(&mut self) {
        Fixed::clear(self);
    }

    #[inline]
    fn retain(&mut self, keep: impl FnMut(&T) -> bool) {
        Fixed::retain(self, keep);
    }

    #[inline]
    fn len(&self) -> usize {
        Fixed::len(self)
    }

    #[inline]
    fn is_empty(&self) -> bool {
        Fixed::is_empty(self)
    }
}

impl<T: Item, const N: usize> Table<T> for [T; N] {
    #[inline]
    fn from_fn(f: impl FnMut(usize) -> T) -> Self {
        std::array::from_fn(f)
    }

    #[inline]
    fn as_slice(&self) -> &[T] {
        self
    }

    #[inline]
    fn as_mut_slice(&mut self) -> &mut [T] {
        self
    }
}

impl<T: Item + Default> Queue<T> for Vec<T> {
    const CAPACITY: usize = usize::MAX;

    fn as_slice(&self) -> &[T] {
        self
    }

    fn as_mut_slice(&mut self) -> &mut [T] {
        self
    }

    fn push(&mut self, item: T) -> Result<(), Full> {
        Vec::push(self, item);
        Ok(())
    }

    fn insert(&mut self, index: usize, item: T) -> Result<(), Full> {
        Vec::insert(self, index, item);
        Ok(())
    }

    fn pop(&mut self) -> Option<T> {
        Vec::pop(self)
    }

    fn remove(&mut self, index: usize) -> T {
        Vec::remove(self, index)
    }

    fn clear(&mut self) {
        Vec::clear(self);
    }

    fn retain(&mut self, keep: impl FnMut(&T) -> bool) {
        Vec::retain(self, keep);
    }
}

/// [`Large`]'s table: an entry for every slot, on the heap.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PerSlot<T>(Box<[T]>);

impl<T> Index<usize> for PerSlot<T> {
    type Output = T;

    fn index(&self, index: usize) -> &T {
        &self.0[index]
    }
}

impl<T> IndexMut<usize> for PerSlot<T> {
    fn index_mut(&mut self, index: usize) -> &mut T {
        &mut self.0[index]
    }
}

impl<T: Item> Table<T> for PerSlot<T> {
    fn from_fn(f: impl FnMut(usize) -> T) -> Self {
        PerSlot((0..LargeSlot::COUNT).map(f).collect())
    }

    fn filled(item: T) -> Self {
        PerSlot(vec![item; LargeSlot::COUNT].into_boxed_slice())
    }

    fn as_slice(&self) -> &[T] {
        &self.0
    }

    fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.0
    }
}

/// An effective casting cost with symbol counts sized for the game layout.
pub type PaymentCost<L> = vellum_card::ManaCost<<L as Layout>::Mana, <L as Layout>::Mana>;
