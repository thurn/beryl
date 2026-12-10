//! The engine's identifiers: object slots, players and game-table indices. Each is its own
//! type, so one cannot pass for another, and "no object" is `Option`, never a reserved value.
//! `Option<Slot>` and `Option<CardIx>` are one byte, like the `u8`s they replace. A layout
//! names its own slot and game-index types ([`SlotId`], [`CardId`]).
//! Implements: none. Names seats, slots and card definitions across layouts.
//!

use std::fmt;
use std::hash::Hash;
use std::num::{NonZeroU8, NonZeroU16};

pub use vellum_card::Seat;

/// Where a slot sits among its game's, which is what it keeps in every numbering
/// ([`SlotId::place`]): its number is one numbering's name for the place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotPlace {
    /// The `usize`th slot of a player's deck.
    Deck(Seat, usize),
    /// The `usize`th slot of the shared pool for tokens, spell copies and cards brought into the game.
    Pool(usize),
}

/// An object slot type, as a [`crate::Layout`] numbers its objects: [`Slot`] for
/// [`crate::Small`], [`LargeSlot`] for [`crate::Large`].
///
/// Every numbering deals its slots out the same way: `DECK_SLOTS` in a row for each of
/// `PLAYERS` players' decks, by seat, then the shared pool for tokens, spell copies and cards brought into the game. How
/// many of each is the numbering's own, so a slot's number differs from one to another and
/// its [`SlotPlace`] does not: a game is taken to another layout place by place
/// ([`SlotId::to`]). Two layouts that deal their slots differently have different slot types,
/// so the number of one is never read as the number of another.
pub trait SlotId:
    Copy + fmt::Debug + fmt::Display + Default + Eq + Ord + Hash + Send + Sync + 'static
{
    /// How many slots there are: 0 to `COUNT - 1`.
    const COUNT: usize;
    /// How many players' decks have slots: the players of a game numbered this way.
    const PLAYERS: usize;
    /// Slots reserved for each player's deck, and so the most cards a deck, a library or a
    /// graveyard holds: player `p`'s cards sit in `p * DECK_SLOTS .. p * DECK_SLOTS + deck
    /// size`.
    const DECK_SLOTS: usize;
    /// The first slot of the shared pool, after every deck's:
    /// the pool is `POOL .. COUNT`.
    const POOL: usize = Self::PLAYERS * Self::DECK_SLOTS;
    /// The words of a [`crate::Bitboard`] over these slots, at least `COUNT` bits.
    type Words: Copy + fmt::Debug + Default + Eq + Hash + Send + Sync + AsRef<[u64]> + AsMut<[u64]>;
    /// Words with no bit set.
    const NO_WORDS: Self::Words;

    /// The slot at `index`, which must be below `COUNT`.
    fn from_index(index: usize) -> Self;

    /// The slot at `index`, if there is one.
    #[inline]
    fn try_from_index(index: usize) -> Option<Self> {
        (index < Self::COUNT).then(|| Self::from_index(index))
    }

    fn index(self) -> usize;

    /// The slot of the `i`th card of `player`'s deck, which must be below `DECK_SLOTS`.
    #[inline]
    fn deck(player: Seat, i: usize) -> Self {
        debug_assert!(i < Self::DECK_SLOTS);
        Self::from_index(player.index() * Self::DECK_SLOTS + i)
    }

    /// How many cards a shared deck may have, the one library both players draw from in the
    /// shared-deck format ([`crate::format::ZoneRule::SharedLibraryAndGraveyard`]): the first
    /// player's deck slots of the narrowest numbering, [`Slot`]'s, then every one of the second
    /// player's ([`SlotId::shared_deck`]). In [`Slot`]'s numbering that is both players'.
    const SHARED_DECK_SLOTS: usize = Slot::DECK_SLOTS + Self::DECK_SLOTS;

    /// The slot of the `i`th card of a shared deck, which must be below
    /// [`SlotId::SHARED_DECK_SLOTS`]. A shared deck has no owner, so its cards fill the first
    /// player's deck slots and then the second player's. They split where [`Slot`]'s first
    /// player's slots end in every numbering, so that each card keeps its place
    /// ([`SlotId::place`]) when a game is widened: in [`Slot`]'s numbering the slots are
    /// `0..n`, and in a wider one they are not.
    #[inline]
    fn shared_deck(i: usize) -> Self {
        debug_assert!(i < Self::SHARED_DECK_SLOTS);
        if i < Slot::DECK_SLOTS {
            Self::deck(Seat::P0, i)
        } else {
            Self::deck(Seat::P1, i - Slot::DECK_SLOTS)
        }
    }

    /// The slots of the shared pool, in ascending order
    /// ([`crate::Layout::TOKEN_POOL`]).
    #[inline]
    fn pool() -> impl Iterator<Item = Self> {
        (Self::POOL..Self::COUNT).map(Self::from_index)
    }

    /// Where the slot sits among its game's.
    #[inline]
    fn place(self) -> SlotPlace {
        let i = self.index();
        if i >= Self::POOL {
            SlotPlace::Pool(i - Self::POOL)
        } else {
            let player = u8::try_from(i / Self::DECK_SLOTS).expect("a seat index fits in u8");
            SlotPlace::Deck(Seat::new(player), i % Self::DECK_SLOTS)
        }
    }

    /// The slot at `place`, if this numbering has one there.
    #[inline]
    fn at(place: SlotPlace) -> Option<Self> {
        match place {
            SlotPlace::Deck(player, i) => (player.index() < Self::PLAYERS && i < Self::DECK_SLOTS)
                .then(|| Self::deck(player, i)),
            SlotPlace::Pool(i) => Self::try_from_index(Self::POOL + i),
        }
    }

    /// The slot at the same place in the numbering `T`, if `T` has one there. The order of
    /// slots is the same in every numbering, so a choice among objects by their order
    /// ([`crate::decision::Candidates`]) names the same object in each.
    #[inline]
    fn to<T: SlotId>(self) -> Option<T> {
        if Self::deals_as::<T>() {
            return T::try_from_index(self.index());
        }
        T::at(self.place())
    }

    /// Whether the numbering `T` deals its slots as this one does, so that a place has the
    /// same number in both.
    #[inline]
    fn deals_as<T: SlotId>() -> bool {
        Self::PLAYERS == T::PLAYERS && Self::DECK_SLOTS == T::DECK_SLOTS
    }

    /// The slot's number as the UI's protocol names it, the same whatever layout its game is
    /// in, so an object keeps its name when its game goes on in [`crate::Large`]: the first two
    /// seats' decks at 256 numbers each, then the pool's 512, then each later seat's deck. A
    /// game of two names its objects as it did before games seated more players, so saved
    /// recordings and fixtures keep their numbers.
    #[inline]
    fn num(self) -> u16 {
        let num = match self.place() {
            SlotPlace::Deck(seat, i) if seat.index() < 2 => seat.index() * PROTOCOL_DECK + i,
            SlotPlace::Pool(i) => PROTOCOL_POOL + i,
            SlotPlace::Deck(seat, i) => PROTOCOL_LATER + (seat.index() - 2) * PROTOCOL_DECK + i,
        };
        u16::try_from(num).expect("slot numbers fit 16 bits")
    }

    /// The slot the UI's protocol names `num` ([`SlotId::num`]), if this numbering has it.
    #[inline]
    fn from_num(num: u16) -> Option<Self> {
        let num = usize::from(num);
        let place = if num < PROTOCOL_POOL {
            SlotPlace::Deck(Seat::ALL[num / PROTOCOL_DECK], num % PROTOCOL_DECK)
        } else if num < PROTOCOL_LATER {
            SlotPlace::Pool(num - PROTOCOL_POOL)
        } else {
            let later = num - PROTOCOL_LATER;
            let seat = Seat::ALL.get(2 + later / PROTOCOL_DECK)?;
            SlotPlace::Deck(*seat, later % PROTOCOL_DECK)
        };
        Self::at(place)
    }

    /// Every slot, in ascending order.
    fn all() -> impl Iterator<Item = Self> {
        (0..Self::COUNT).map(Self::from_index)
    }
}

/// The protocol's numbers for a deck's slots ([`SlotId::num`]): as many as the widest deck.
const PROTOCOL_DECK: usize = LargeSlot::DECK_SLOTS;
/// The first protocol number of the pool, after the first two seats' decks.
const PROTOCOL_POOL: usize = 2 * PROTOCOL_DECK;
/// The first protocol number of the third seat's deck, after the pool.
const PROTOCOL_LATER: usize = PROTOCOL_POOL + LargeSlot::COUNT - LargeSlot::POOL;

/// An object slot: the index of an object in the state (architecture §4.2). It stores the
/// slot plus one, so `Option<Slot>` is one byte; slot 255 does not exist.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Slot(NonZeroU8);

impl Slot {
    /// How many slots there are: 0 to 254.
    pub const COUNT: usize = u8::MAX as usize;

    /// The slot at `index`.
    ///
    /// # Panics
    ///
    /// If `index` is 255, which is no slot.
    #[inline]
    pub const fn new(index: u8) -> Slot {
        match NonZeroU8::new(index.wrapping_add(1)) {
            Some(n) => Slot(n),
            None => panic!("slot 255 does not exist"),
        }
    }

    /// The slot at `index`, if there is one.
    #[inline]
    pub const fn try_new(index: u8) -> Option<Slot> {
        match NonZeroU8::new(index.wrapping_add(1)) {
            Some(n) => Some(Slot(n)),
            None => None,
        }
    }

    #[inline]
    pub const fn get(self) -> u8 {
        self.0.get() - 1
    }

    #[inline]
    pub const fn index(self) -> usize {
        self.get() as usize
    }

    /// Every slot, in ascending order.
    pub fn all() -> impl Iterator<Item = Slot> {
        (0..u8::MAX).map(Slot::new)
    }
}

/// [`crate::Small`]'s deal: two players, 100 slots a deck, and the other 55 of its 255 slots
/// for the pool.
impl SlotId for Slot {
    const COUNT: usize = Slot::COUNT;
    const PLAYERS: usize = 2;
    const DECK_SLOTS: usize = 100;
    type Words = [u64; 4];
    const NO_WORDS: [u64; 4] = [0; 4];

    #[inline]
    fn from_index(index: usize) -> Slot {
        debug_assert!(index < Self::COUNT);
        Slot::new(u8::try_from(index).expect("a Small slot fits in u8"))
    }

    #[inline]
    fn index(self) -> usize {
        Slot::index(self)
    }

    fn all() -> impl Iterator<Item = Slot> {
        Slot::all()
    }
}

impl From<Slot> for LargeSlot {
    /// The slot at the same place ([`SlotId::to`]).
    #[inline]
    fn from(slot: Slot) -> LargeSlot {
        slot.to().expect("every place has a slot in Large")
    }
}

/// A slot of [`crate::Large`]'s, eight times as many as [`Slot`]'s. It stores the slot plus
/// one, so `Option<LargeSlot>` is two bytes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LargeSlot(NonZeroU16);

/// [`crate::Large`]'s deal: [`Seat::MAX`] players, 256 slots a deck, and the other 512 of its
/// 2,048 slots for the pool.
impl SlotId for LargeSlot {
    const COUNT: usize = 2048;
    const PLAYERS: usize = Seat::MAX;
    const DECK_SLOTS: usize = 256;
    type Words = [u64; 32];
    const NO_WORDS: [u64; 32] = [0; 32];

    #[inline]
    fn from_index(index: usize) -> LargeSlot {
        assert!(index < Self::COUNT, "slot {index} does not exist");
        let index = u16::try_from(index).expect("a Large slot fits in u16");
        LargeSlot(NonZeroU16::new(index + 1).expect("one more than an index"))
    }

    #[inline]
    fn index(self) -> usize {
        usize::from(self.0.get() - 1)
    }
}

/// Slot 0, as [`Slot`]'s default.
impl Default for LargeSlot {
    #[inline]
    fn default() -> LargeSlot {
        LargeSlot::from_index(0)
    }
}

impl fmt::Debug for LargeSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Slot({})", self.index())
    }
}

impl fmt::Display for LargeSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.index().fmt(f)
    }
}

/// Slot 0: filler for fixed-capacity arrays, never a meaning of its own.
impl Default for Slot {
    #[inline]
    fn default() -> Slot {
        Slot::new(0)
    }
}

impl fmt::Debug for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Slot({})", self.get())
    }
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.get().fmt(f)
    }
}

/// A game-table index type, as a [`crate::Layout`] stores a card: [`CardIx`] for
/// [`crate::Small`], [`LargeCardIx`] for [`crate::Large`]. Its width is how many distinct
/// cards, tokens and emblems a game of that layout may contain ([`crate::GameTable::len`]).
///
/// An index means the same card in every numbering: only how many there are differs. The
/// game table is not generic over the layout, so it takes an index of any numbering and
/// gives one of whichever its caller stores.
pub trait CardId: Copy + fmt::Debug + Default + Eq + Ord + Hash + Send + Sync + 'static {
    /// How many indices there are: 0 to `COUNT - 1`.
    const COUNT: usize;
    /// Index 0: filler for fixed-capacity arrays and unused slots, never a meaning of its own.
    const FIRST: Self;

    /// The game index `index`.
    ///
    /// # Panics
    ///
    /// If `index` is not below `COUNT`. An index of a game table is, whenever a state of this
    /// numbering's layout was made for that table ([`crate::State::deal`]).
    fn from_index(index: usize) -> Self;

    /// The game index `index`, if there is one.
    #[inline]
    fn try_from_index(index: usize) -> Option<Self> {
        (index < Self::COUNT).then(|| Self::from_index(index))
    }

    fn index(self) -> usize;

    /// The same index in the numbering `T`, if `T` has it.
    #[inline]
    fn to<T: CardId>(self) -> Option<T> {
        T::try_from_index(self.index())
    }

    /// The same index among [`LargeCardIx`]s, the widest numbering: how a record kept outside
    /// any layout names a card, as [`crate::chance::Random`] does.
    #[inline]
    fn wide(self) -> LargeCardIx {
        self.to().expect("every game index is one of the widest")
    }
}

/// A card's index in the game table (architecture §6.4): what a [`crate::Small`] `State`
/// stores for a card. It stores the index plus one, so `Option<CardIx>` is one byte; a game
/// in `Small` has at most 255 distinct cards.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CardIx(NonZeroU8);

impl CardIx {
    /// How many indices there are: 0 to 254.
    pub const COUNT: usize = u8::MAX as usize;

    /// The game index `index`.
    ///
    /// # Panics
    ///
    /// If `index` is 255, beyond any table.
    #[inline]
    pub const fn new(index: u8) -> CardIx {
        match NonZeroU8::new(index.wrapping_add(1)) {
            Some(n) => CardIx(n),
            None => panic!("game index 255 does not exist"),
        }
    }

    /// The game index `index`, if there is one.
    #[inline]
    pub const fn try_new(index: u8) -> Option<CardIx> {
        match NonZeroU8::new(index.wrapping_add(1)) {
            Some(n) => Some(CardIx(n)),
            None => None,
        }
    }

    #[inline]
    pub const fn get(self) -> u8 {
        self.0.get() - 1
    }

    #[inline]
    pub const fn index(self) -> usize {
        self.get() as usize
    }
}

impl CardId for CardIx {
    const COUNT: usize = CardIx::COUNT;
    const FIRST: CardIx = CardIx::new(0);

    #[inline]
    fn from_index(index: usize) -> CardIx {
        // One comparison, as `CardIx::new` makes of a byte, and no wider index is cut down
        // to pass for a card of its own.
        assert!(index < Self::COUNT, "a game index past the 255 of a byte");
        CardIx::new(u8::try_from(index).expect("a Small game index fits in u8"))
    }

    #[inline]
    fn index(self) -> usize {
        CardIx::index(self)
    }
}

/// Index 0 ([`CardId::FIRST`]).
impl Default for CardIx {
    #[inline]
    fn default() -> CardIx {
        CardIx::FIRST
    }
}

impl fmt::Debug for CardIx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CardIx({})", self.get())
    }
}

/// A card's index in the game table as [`crate::Large`] stores it: 65,535 of them, so a game
/// there may contain that many distinct cards. It stores the index plus one, so
/// `Option<LargeCardIx>` is two bytes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LargeCardIx(NonZeroU16);

impl CardId for LargeCardIx {
    const COUNT: usize = 65_535;
    const FIRST: LargeCardIx = LargeCardIx(NonZeroU16::MIN);

    #[inline]
    fn from_index(index: usize) -> LargeCardIx {
        assert!(index < Self::COUNT, "game index {index} does not exist");
        let index = u16::try_from(index).expect("a Large game index fits in u16");
        LargeCardIx(NonZeroU16::new(index + 1).expect("one more than an index"))
    }

    #[inline]
    fn index(self) -> usize {
        usize::from(self.0.get() - 1)
    }
}

/// Index 0 ([`CardId::FIRST`]).
impl Default for LargeCardIx {
    #[inline]
    fn default() -> LargeCardIx {
        LargeCardIx::FIRST
    }
}

impl From<CardIx> for LargeCardIx {
    /// The same index ([`CardId::wide`]).
    #[inline]
    fn from(card: CardIx) -> LargeCardIx {
        card.wide()
    }
}

impl fmt::Debug for LargeCardIx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CardIx({})", self.index())
    }
}

const _: () = assert!(size_of::<Option<Slot>>() == 1);
const _: () = assert!(size_of::<Option<LargeSlot>>() == 2);
const _: () = assert!(size_of::<Option<CardIx>>() == 1);
const _: () = assert!(size_of::<Option<LargeCardIx>>() == 2);
const _: () = assert!(size_of::<Seat>() == 1);

#[cfg(test)]
mod tests {
    use super::{CardId, CardIx, LargeCardIx, LargeSlot, Seat, Slot, SlotId, SlotPlace};

    #[test]
    fn slots_round_trip_and_255_is_none() {
        assert_eq!(Slot::new(0).get(), 0);
        assert_eq!(Slot::new(254).get(), 254);
        assert_eq!(Slot::try_new(255), None);
        assert_eq!(Slot::all().count(), Slot::COUNT);
        assert_eq!(CardIx::new(254).index(), 254);
        assert_eq!(LargeSlot::from(Slot::new(99)).index(), 99);
        assert_eq!(
            LargeSlot::try_from_index(2047).map(LargeSlot::index),
            Some(2047)
        );
        assert_eq!(LargeSlot::try_from_index(2048), None);
    }

    #[test]
    fn a_slot_keeps_its_place_in_every_numbering() {
        // The last card of the second deck, and the first slot of the pool.
        assert_eq!(Slot::new(199).place(), SlotPlace::Deck(Seat::P1, 99));
        assert_eq!(Slot::new(200).place(), SlotPlace::Pool(0));
        assert_eq!(Slot::deck(Seat::P1, 0), Slot::new(100));
        assert_eq!(Slot::pool().count(), 55);
        let mut last = None;
        for slot in Slot::all() {
            let wide: LargeSlot = slot.to().unwrap();
            assert_eq!(wide.place(), slot.place());
            assert_eq!(wide.to::<Slot>(), Some(slot));
            assert_eq!(slot.to::<Slot>(), Some(slot));
            // The order is the same, so a choice by order names the same object.
            assert!(last < Some(wide));
            last = Some(wide);
            assert_eq!(wide.num(), slot.num());
            assert_eq!(Slot::from_num(slot.num()), Some(slot));
        }
    }

    #[test]
    fn a_place_past_a_numbering_has_no_slot_in_it() {
        let card_101 = LargeSlot::deck(Seat::P0, 100);
        assert_eq!(card_101.index(), 100);
        assert_eq!(card_101.to::<Slot>(), None);
        assert_eq!(Slot::at(SlotPlace::Deck(Seat::P1, 100)), None);
        let token_56 = LargeSlot::at(SlotPlace::Pool(55)).unwrap();
        assert_eq!(token_56.index(), 6 * 256 + 55);
        assert_eq!(token_56.to::<Slot>(), None);
        assert_eq!(Slot::from_num(token_56.num()), None);
        assert_eq!(LargeSlot::at(SlotPlace::Pool(512)), None);
        assert_eq!(LargeSlot::pool().count(), 512);
    }

    #[test]
    fn a_game_index_is_the_same_card_in_every_numbering() {
        let last = CardIx::new(254);
        assert_eq!(last.wide().index(), 254);
        assert_eq!(last.wide().to::<CardIx>(), Some(last));
        assert_eq!(CardIx::try_from_index(255), None);
        // The first index Small cannot name, and the last Large can.
        let past = LargeCardIx::from_index(255);
        assert_eq!(past.to::<CardIx>(), None);
        assert_eq!(
            LargeCardIx::try_from_index(65_534).map(CardId::index),
            Some(65_534)
        );
        assert_eq!(LargeCardIx::try_from_index(65_535), None);
        assert_eq!(LargeCardIx::FIRST.index(), 0);
        assert_eq!(<CardIx as CardId>::FIRST, CardIx::default());
    }

    #[test]
    fn seats_are_numbered_from_zero() {
        assert_eq!(Seat::try_new(6), None);
        assert_eq!(Seat::new(1).index(), 1);
        assert_eq!(Seat::new(5), Seat::P5);
        assert_eq!(Seat::ALL.map(Seat::index), [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn every_seat_has_its_own_deck_slots_in_large() {
        for seat in Seat::ALL {
            let first = LargeSlot::deck(seat, 0);
            let last = LargeSlot::deck(seat, LargeSlot::DECK_SLOTS - 1);
            assert_eq!(first.index(), seat.index() * 256);
            assert_eq!(first.place(), SlotPlace::Deck(seat, 0));
            assert_eq!(last.place(), SlotPlace::Deck(seat, 255));
            // Small has slots only for the first two seats' decks.
            assert_eq!(first.to::<Slot>().is_some(), seat.index() < 2);
        }
        assert_eq!(LargeSlot::POOL, 1536);
        assert_eq!(LargeSlot::from_index(1536).place(), SlotPlace::Pool(0));
    }

    #[test]
    fn protocol_numbers_name_every_large_slot_once_and_keep_a_game_of_twos() {
        // A game of two names its objects as it did when Large seated two.
        assert_eq!(Slot::deck(Seat::P1, 3).num(), 259);
        assert_eq!(Slot::pool().next().unwrap().num(), 512);
        assert_eq!(LargeSlot::deck(Seat::P2, 0).num(), 1024);
        assert_eq!(LargeSlot::deck(Seat::P5, 255).num(), 2047);
        let mut seen = vec![false; LargeSlot::COUNT];
        for slot in LargeSlot::all() {
            let num = slot.num();
            assert!(!std::mem::replace(&mut seen[usize::from(num)], true));
            assert_eq!(LargeSlot::from_num(num), Some(slot));
        }
        assert_eq!(LargeSlot::from_num(2048), None);
    }
}
