//! The Trackers store: what happened this turn that a card of the game reads.
//!
//! A tracker is noted by the rules as the thing happens ([`State::track`]) and read later
//! in the same turn ([`State::tracked`]). It is no memo: a memo is written once and lasts
//! as long as its object, where the turn resets a tracker whole. And it is kept only in a
//! game with a card that reads it. Each kind names its [`Capability`], which
//! [`GameTable::new`] finds once from the game's cards, so in every other game the write is
//! one AND of the table's capabilities and the store stays empty.
//!
//! The store has two shapes, both of this turn: the kinds keyed by permanent ([`Tracker`]),
//! each a set of slots, and the kinds kept for each player ([`Count`]), each a `u8` per
//! player. A count of the whole game, or one that outlasts the turn, joins with a shape and
//! a span of its own, as its first reader does.
//!
//! Implements: none. Stores per-turn activity that card abilities query.

use std::hash::{Hash, Hasher};

use vellum_card::Colors;

use crate::bitboard::Bitboard;
use crate::fit::{Misfit, fits_number};
use crate::fixed::Full;
use crate::ids::{Seat, SlotId};
use crate::invariants::{At, Violation, check};
use crate::layout::{Layout, Number, Small, Table};
use crate::observation::Observation;
use crate::reference::Permanent;
use crate::relayout::{Relayout, bits, number, per_player};
use crate::state::{State, Zone};
use crate::store::{Duration, Ended, Store};
use crate::table::{Capability, GameTable};

/// A closed list of kinds the store keeps: from it the enum, its order in the store and each
/// kind's capability and words are written, so a new kind is an entry here and its reader.
/// Each entry names the [`Capability`] of its own name, which a game's cards must have for
/// the kind to be kept, and what it says in a save's description. A `const fn` cannot
/// enumerate an enum's variants.
macro_rules! kinds {
    (
        $(#[$enum_doc:meta])*
        $kind:ident {
            $($(#[$doc:meta])* $variant:ident = $words:literal),* $(,)?
        }
    ) => {
        $(#[$enum_doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $kind {
            $($(#[$doc])* $variant),*
        }

        impl $kind {
            /// Every kind, in the order of the store.
            pub const ALL: [$kind; [$($kind::$variant),*].len()] = [$($kind::$variant),*];

            /// What a game's cards must be able to do for it to be kept, the capability of
            /// its own name: with no card that reads it, nothing writes it.
            #[inline]
            pub const fn capability(self) -> Capability {
                match self {
                    $($kind::$variant => Capability::$variant),*
                }
            }

            /// The position of this kind in [`Self::ALL`].
            const fn index(self) -> usize {
                self as usize
            }

            /// What it says, as a save's description words it.
            fn words(self) -> &'static str {
                match self {
                    $($kind::$variant => $words),*
                }
            }
        }
    };
}

kinds! {
    /// A kind of tracker keyed by permanent: the closed list. Each is a fact about a permanent that
    /// ends with the turn, or as the permanent leaves the battlefield (see [CR 400.7]: "An object that
    /// moves from one zone to another becomes a new object with no memory of, or relation to, its
    /// previous existence.").
    ///
    /// [CR 400.7]: https://yawgatog.com/resources/magic-rules/#R4007
    Tracker {
        /// The permanent entered the battlefield this turn. The rules never ask; a static
        /// ability may, in its condition (`vellum_card`'s `Condition::EnteredThisTurn`).
        EnteredThisTurn = "entered this turn",
        /// A loyalty ability of the permanent was activated this turn (see [CR 606.3]): "A player
        /// may activate a loyalty ability of a permanent they control any time they have
        /// priority and the stack is empty during a main phase of their turn, but only if no
        /// player has previously activated a loyalty ability of that permanent that turn."
        ///
        /// [CR 606.3]: https://yawgatog.com/resources/magic-rules/#R6063
        LoyaltyActivated = "had a loyalty ability activated this turn",
        /// The permanent was declared as an attacker. A permanent put onto the battlefield
        /// attacking never "attacked" for the purposes of effects (see [CR 508.4]).
        ///
        /// [CR 508.4]: https://yawgatog.com/resources/magic-rules/#R5084
        AttackedThisTurn = "attacked this turn",
    }
}

kinds! {
    /// A kind of count kept for each player: the closed list. Each is how many times
    /// something the player did happened this turn.
    Count {
        /// The spells the player cast this turn, each counted as it becomes cast (see [CR 601.2i]):
        /// "the spell becomes cast." Storm reads it, and `vellum_card`'s `Amount::SpellsCast`.
        ///
        /// [CR 601.2i]: https://yawgatog.com/resources/magic-rules/#R6012i
        SpellsCast = "spells cast this turn",
        /// The cards the player drew this turn (see [CR 121.1]): "A player draws a card by putting the
        /// top card of their library into their hand." `vellum_card`'s `Amount::CardsDrawn` reads
        /// it.
        ///
        /// [CR 121.1]: https://yawgatog.com/resources/magic-rules/#R1211
        CardsDrawn = "cards drawn this turn",
        /// The cards the player drew in their most recent draw step, so that the first is
        /// told from the others (see [CR 504.1]): "First, the active player draws a card."
        /// `vellum_card`'s `Condition::DrewInDrawStep` reads it.
        ///
        /// [CR 504.1]: https://yawgatog.com/resources/magic-rules/#R5041
        DrewInDrawStep = "cards drawn in their most recent draw step",
        /// The creatures the player declared as attackers this turn. A creature put onto the
        /// battlefield attacking never "attacked" for effects (see [CR 508.4]).
        /// `vellum_card`'s `Condition::AttackedThisTurn` reads it.
        ///
        /// [CR 508.4]: https://yawgatog.com/resources/magic-rules/#R5084
        AttackersDeclared = "creatures declared as attackers this turn",
        /// The life the player lost this turn, to damage, to an effect and to a payment alike
        /// (see [CR 119.3]): "If an effect causes a player to gain life or lose life, that
        /// player's life total is adjusted accordingly." A player who pays life loses it, and
        /// damage dealt to a player causes them to lose that much life (see CR 120.3a).
        /// `vellum_card`'s `Condition::LostLifeThisTurn` reads it.
        ///
        /// [CR 119.3]: https://yawgatog.com/resources/magic-rules/#R1193
        LifeLost = "life lost this turn",
    }
}

/// A fact of a player's turn kept as one bit of a byte, where a count would cost the store
/// room it does not have: whether it happened, not how often. The turn clears it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TurnFlag {
    /// A permanent the player controlled left the battlefield this turn, moving from the
    /// battlefield to another zone (see [CR 603.6c]): "Leaves-the-battlefield abilities
    /// trigger when a permanent moves from the battlefield to another zone". `vellum_card`'s
    /// `Condition::PermanentLeftBattlefield` reads it.
    ///
    /// [CR 603.6c]: https://yawgatog.com/resources/magic-rules/#R6036c
    LeftBattlefield,
    /// The player gained life this turn (see [CR 119.3]): "If an effect causes a player to
    /// gain life or lose life, that player's life total is adjusted accordingly."
    ///
    /// [CR 119.3]: https://yawgatog.com/resources/magic-rules/#R1193
    LifeGained,
    /// The player cast a noncreature spell this turn, counted as it becomes cast (see
    /// [CR 601.2i]): "the spell becomes cast."
    ///
    /// [CR 601.2i]: https://yawgatog.com/resources/magic-rules/#R6012i
    NoncreatureSpellCast,
    /// The player was dealt damage this turn, as bloodthirst asks (see CR 702.54a). Kept only
    /// in a game with [`Capability::DealtDamageThisTurn`].
    DealtDamage,
    /// The player's speed increased this turn: start your engines raises it at most once
    /// each turn. Kept only in a game with [`Capability::Speed`]. No rule sets it yet.
    SpeedIncreased,
}

impl TurnFlag {
    /// What a game's cards must be able to do for the flag to be kept.
    #[inline]
    pub const fn capability(self) -> Capability {
        match self {
            TurnFlag::LeftBattlefield => Capability::LeftBattlefield,
            TurnFlag::LifeGained => Capability::LifeGained,
            TurnFlag::NoncreatureSpellCast => Capability::NoncreatureSpellsCast,
            TurnFlag::DealtDamage => Capability::DealtDamageThisTurn,
            TurnFlag::SpeedIncreased => Capability::Speed,
        }
    }

    /// The flag's bit in a player's byte.
    #[inline]
    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// A fact of a player's game kept as one bit of a byte, which the turn does not clear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GameFlag {
    /// The player has cast a spell this game, noted as it becomes cast (see [CR 601.2i]):
    /// "the spell becomes cast."
    ///
    /// [CR 601.2i]: https://yawgatog.com/resources/magic-rules/#R6012i
    CastSpellThisGame,
}

impl GameFlag {
    /// What a game's cards must be able to do for the flag to be kept.
    #[inline]
    pub const fn capability(self) -> Capability {
        match self {
            GameFlag::CastSpellThisGame => Capability::SpellsCastThisGame,
        }
    }
}

/// The Trackers store: for each kind keyed by permanent, the permanents it is noted of; for
/// each player, their counts, their flags of the turn, and the colors of the
/// spells they cast this turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trackers<L: Layout = Small> {
    sets: [Bitboard<L::Slot>; Tracker::ALL.len()],
    counts: L::PerPlayer<[L::Count; Count::ALL.len()]>,
    /// Each player's [`TurnFlag`]s, one bit each. The turn clears them.
    turn_flags: L::PerPlayer<u8>,
    /// Each player's spell count for the entire game.
    game_spells_cast: L::PerPlayer<L::Count>,
    /// The colors of the spells each player cast this turn, kept in a game with
    /// [`Capability::SpellColorsCast`]. The turn clears them.
    colors_cast: L::PerPlayer<Colors>,
}

/// Hashes the original two sets, and includes the original three counts, later counts and
/// attack history when present so states from games without those facts keep their saved
/// hashes.
impl<L: Layout> Hash for Trackers<L> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.sets[..2].hash(h);
        if self
            .counts
            .iter()
            .flat_map(|c| &c[..3])
            .any(|&n| n > L::Count::ZERO)
        {
            // What an array of each player's first three counts fed.
            self.counts.as_slice().len().hash(h);
            for c in self.counts.iter() {
                [c[0], c[1], c[2]].hash(h);
            }
        }
        for count in &Count::ALL[3..] {
            if self
                .counts
                .iter()
                .any(|c| c[count.index()] > L::Count::ZERO)
            {
                count.hash(h);
                for c in self.counts.iter() {
                    c[count.index()].hash(h);
                }
            }
        }
        let attacked = self.sets[Tracker::AttackedThisTurn.index()];
        if !attacked.is_empty() {
            Tracker::AttackedThisTurn.hash(h);
            attacked.hash(h);
        }
        if self.turn_flags.iter().any(|&f| f != 0) {
            1u8.hash(h);
            self.turn_flags.iter().for_each(|f| f.hash(h));
        }
        if self.game_spells_cast.iter().any(|&f| !f.is_zero()) {
            2u8.hash(h);
            self.game_spells_cast.iter().for_each(|f| f.hash(h));
        }
        if self.colors_cast.iter().any(|&c| c != Colors::NONE) {
            3u8.hash(h);
            self.colors_cast.iter().for_each(|c| c.hash(h));
        }
    }
}

/// Copied with the state that holds it ([`State<Small>`] is `Copy`).
impl Copy for Trackers<Small> {}

/// The store is 112 bytes in [`Small`]: a set of slots for each kind keyed by permanent, then
/// for each of the two players a byte for each count, a byte of turn flags, a byte of game
/// flags and a byte of colors cast, padded to the sets' alignment. Five counts and three
/// bytes of flags and colors of two players fill all sixteen bytes, so a sixth count costs
/// the store eight more. The state's room (the crate's contract, "Stores") counts on it.
const _: () = assert!(size_of::<Trackers<Small>>() == 32 * Tracker::ALL.len() + 16);

impl<L: Layout> Trackers<L> {
    /// The next turn begins: nothing has happened in it. Every kind so far is of this turn.
    #[inline]
    pub(crate) fn begin_turn(&mut self) {
        *self = Trackers {
            game_spells_cast: self.game_spells_cast.clone(),
            ..Self::empty()
        };
    }

    /// Sets `player`'s `count` to `n`.
    #[inline]
    pub(crate) fn set_count(&mut self, count: Count, player: Seat, n: L::Count) {
        self.counts[player.index()][count.index()] = n;
    }

    /// Notes `tracker` of the permanent in `slot`, or no longer.
    #[inline]
    pub(crate) fn set(&mut self, tracker: Tracker, slot: L::Slot, on: bool) {
        let set = &mut self.sets[tracker.index()];
        if on {
            set.insert(slot);
        } else {
            set.remove(slot);
        }
    }

    /// Copies every per-permanent tracker membership from `from` onto `to`.
    #[inline]
    pub(crate) fn clone_slot(&mut self, from: L::Slot, to: L::Slot) {
        for set in &mut self.sets {
            if set.contains(from) {
                set.insert(to);
            }
        }
    }

    /// Ends every tracker and count that no card of `t` reads: what a game played on `t` would
    /// not have kept.
    pub(crate) fn forget_unread(&mut self, t: &GameTable) {
        for tracker in Tracker::ALL {
            if !t.can(tracker.capability()) {
                self.sets[tracker.index()] = Bitboard::EMPTY;
            }
        }
        for count in Count::ALL {
            if !t.can(count.capability()) {
                for counts in self.counts.as_mut_slice() {
                    counts[count.index()] = L::Count::ZERO;
                }
            }
        }
        let turn_kept = kept_turn_flags(t);
        for player in 0..L::Slot::PLAYERS {
            self.turn_flags[player] &= turn_kept;
            if !t.can(Capability::SpellsCastThisGame) {
                self.game_spells_cast[player] = L::Count::ZERO;
            }
            if !t.can(Capability::SpellColorsCast) {
                self.colors_cast[player] = Colors::NONE;
            }
        }
    }
}

/// The bits of [`TurnFlag`] that some card of `t` reads.
fn kept_turn_flags(t: &GameTable) -> u8 {
    [
        TurnFlag::LeftBattlefield,
        TurnFlag::LifeGained,
        TurnFlag::NoncreatureSpellCast,
        TurnFlag::DealtDamage,
        TurnFlag::SpeedIncreased,
    ]
    .into_iter()
    .filter(|flag| t.can(flag.capability()))
    .fold(0, |bits, flag| bits | flag.bit())
}

impl<L: Layout> Store<L> for Trackers<L> {
    #[inline]
    fn empty() -> Self {
        Trackers {
            sets: [Bitboard::EMPTY; Tracker::ALL.len()],
            counts: Table::filled([L::Count::ZERO; Count::ALL.len()]),
            turn_flags: Table::filled(0),
            game_spells_cast: Table::filled(L::Count::ZERO),
            colors_cast: Table::filled(Colors::NONE),
        }
    }

    /// None. A tracker is about a permanent, and the zone move ends a permanent's where it
    /// unlists it from the battlefield, by clearing its bit in each set. Through the keyed slots,
    /// every permanent that entered this turn would leave by the stores' rare path.
    #[inline]
    fn keys(&self) -> Bitboard<L::Slot> {
        Bitboard::EMPTY
    }

    /// None: a tracker is a fact about one permanent.
    #[inline]
    fn names(&self) -> Bitboard<L::Slot> {
        Bitboard::EMPTY
    }

    /// Ends what is tracked of the permanent in `slot`, as it leaves the battlefield. The
    /// state has nothing to settle: the slot was no key, and the layers read no tracker.
    #[inline]
    fn forget(&mut self, slot: L::Slot) -> Ended {
        for set in &mut self.sets {
            set.remove(slot);
        }
        Ended::default()
    }

    /// Nothing: a tracker lasts for the turn, which the kernel itself begins
    /// ([`State::begin_turn`]).
    #[inline]
    fn expire(&mut self, _: Duration) -> Ended {
        Ended::default()
    }

    /// Whether every tracked count fits layout `M`.
    fn fits<M: Layout>(&self) -> Result<(), Misfit> {
        for counts in self.counts.iter() {
            for &n in counts {
                fits_number::<M::Count>("tracker count", n.to_i64())?;
            }
        }
        Ok(())
    }

    /// The battlefield zone set omits phased-out permanents for gameplay, but they still have
    /// trackers. See [CR 702.26d]: "The phasing event doesn't actually cause a permanent to change
    /// zones or control, even though it's treated as though it's not on the battlefield and
    /// not under its controller's control while it's phased out."
    ///
    /// [CR 702.26d]: https://yawgatog.com/resources/magic-rules/#R70226d
    fn check(&self, s: &State<L>, t: &GameTable) -> Result<(), Violation> {
        let battlefield = s.in_zone(Zone::Battlefield) | s.phased_out();
        for tracker in Tracker::ALL {
            let set = self.sets[tracker.index()];
            let stray = (set & !battlefield).iter().next();
            check(
                stray.is_none(),
                "a tracker of an object off the battlefield",
                stray.map(|slot| At::Slot(slot.index())),
            )?;
            check(
                set.is_empty() || t.can(tracker.capability()),
                "a tracker kept that no card of the game reads",
                None,
            )?;
        }
        for count in Count::ALL {
            let mut each = s
                .players()
                .in_seat_order()
                .map(|p| (p, self.counts[p.index()][count.index()]));
            check(
                each.all(|(_, n)| n.is_zero()) || t.can(count.capability()),
                "a count kept that no card of the game reads",
                None,
            )?;
        }
        let turn_kept = kept_turn_flags(t);
        check(
            s.players().in_seat_order().all(|p| {
                self.turn_flags[p.index()] & !turn_kept == 0
                    && (self.game_spells_cast[p.index()].is_zero()
                        || t.can(Capability::SpellsCastThisGame))
                    && (self.colors_cast[p.index()] == Colors::NONE
                        || t.can(Capability::SpellColorsCast))
            }),
            "a flag or color kept that no card of the game reads",
            None,
        )?;
        // A player's draw step is in their own turn (see CR 504.1).
        let active = s.turn().active();
        check(
            s.players().in_seat_order().all(|p| {
                p == active || self.counts[p.index()][Count::DrewInDrawStep.index()].is_zero()
            }),
            "a card drawn in the draw step of a player whose turn it is not",
            None,
        )?;
        Ok(())
    }

    /// The first permanent a tracker is noted of, or the first count above zero: beginning
    /// the turn again would begin it with none. A checkpoint is taken as the upkeep begins,
    /// when nothing has yet entered, no loyalty ability has been activated, no spell cast and
    /// no card drawn, so there is none to save.
    fn lingering(&self, s: &State<L>, t: &GameTable) -> Option<String> {
        let tracked = Tracker::ALL.into_iter().find_map(|tracker| {
            let slot = self.sets[tracker.index()].iter().next()?;
            Some(format!("{} {}", t.def(s.card(slot)).name, tracker.words()))
        });
        tracked.or_else(|| {
            s.players().in_seat_order().find_map(|player| {
                Count::ALL
                    .into_iter()
                    .find_map(|count| {
                        let n = self.counts[player.index()][count.index()];
                        (n > L::Count::ZERO).then(|| format!("{player:?}: {n} {}", count.words()))
                    })
                    .or_else(|| {
                        let flags = self.turn_flags[player.index()];
                        (flags != 0).then(|| format!("{player:?}: turn flags {flags:#04b}"))
                    })
                    .or_else(|| {
                        let colors = self.colors_cast[player.index()];
                        (colors != Colors::NONE)
                            .then(|| format!("{player:?}: cast {colors:?} spells this turn"))
                    })
            })
        })
    }
}

impl<L: Layout> Relayout for Trackers<L> {
    type In<M: Layout> = Trackers<M>;

    fn relayout<M: Layout>(&self) -> Trackers<M> {
        Trackers {
            sets: self.sets.map(bits),
            counts: per_player(
                &self.counts,
                |counts| counts.map(number),
                || std::array::from_fn(|_| M::Count::ZERO),
            ),
            turn_flags: per_player(&self.turn_flags, |&flags| flags, || 0),
            game_spells_cast: per_player(&self.game_spells_cast, |&n| number(n), || M::Count::ZERO),
            colors_cast: per_player(&self.colors_cast, |&colors| colors, || Colors::NONE),
        }
    }
}

/// What the Trackers store holds about one permanent, to compare two by
/// ([`State::signature`]): the kinds noted of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Tracked(u8);

/// A bit for each kind of the list.
const _: () = assert!(Tracker::ALL.len() <= u8::BITS as usize);

impl Tracked {
    /// Whether `tracker` is noted of the permanent.
    #[inline]
    pub fn has(self, tracker: Tracker) -> bool {
        self.0 & (1 << tracker.index()) != 0
    }
}

impl<L: Layout> State<L> {
    /// Notes `tracker` of `permanent`, for the rest of the turn or until it leaves the
    /// battlefield: the rules call it as the thing happens. In a game no card of which reads
    /// the tracker it writes nothing, at the cost of one AND. No event: it is part of what
    /// the rules were doing, and the layers read no tracker.
    #[inline]
    pub fn track(&mut self, t: &GameTable, tracker: Tracker, permanent: Permanent<L>) {
        if t.can(tracker.capability()) {
            self.trackers.set(tracker, permanent.slot(), true);
        }
    }

    /// Whether `tracker` is noted of the permanent in `slot`: a bit tested. Never, in a
    /// game no card of which reads it.
    #[inline]
    pub fn tracked(&self, tracker: Tracker, slot: L::Slot) -> bool {
        self.trackers.sets[tracker.index()].contains(slot)
    }

    /// Everything tracked of the permanent in `slot`: for [`State::signature`], tools,
    /// tests and a view. The rules ask by kind.
    #[inline]
    pub fn trackers(&self, slot: L::Slot) -> Tracked {
        let mut found = 0;
        for tracker in Tracker::ALL {
            found |= u8::from(self.tracked(tracker, slot)) << tracker.index();
        }
        Tracked(found)
    }
}

impl<L: Layout> State<L> {
    /// Adds one to `player`'s `count` for the rest of the turn: the rules call it as the
    /// thing happens. In a game no card of which reads the count it writes nothing, at the
    /// cost of one AND. No event: it is part of what the rules were doing. [`Full`] if the
    /// count would overflow [`Layout::Count`].
    #[inline]
    pub fn count(&mut self, t: &GameTable, count: Count, player: Seat) -> Result<(), Full> {
        self.count_by(t, count, player, L::Count::ONE)
    }

    /// Adds `by` to `player`'s `count` for the rest of the turn, as [`State::count`] adds one:
    /// for a count of an amount, such as [`Count::LifeLost`]. [`Full`] if the count would
    /// overflow [`Layout::Count`].
    #[inline]
    pub fn count_by(
        &mut self,
        t: &GameTable,
        count: Count,
        player: Seat,
        by: L::Count,
    ) -> Result<(), Full> {
        if t.can(count.capability()) {
            let n = &mut self.trackers.counts[player.index()][count.index()];
            *n = n.checked_add(by).ok_or(Full::here())?;
        }
        Ok(())
    }

    /// How many times `player`'s `count` happened this turn. Zero, in a game no card of
    /// which reads it.
    #[inline]
    pub fn counted(&self, count: Count, player: Seat) -> L::Count {
        self.trackers.counts[player.index()][count.index()]
    }
}

impl<L: Layout> State<L> {
    /// Notes `flag` of `player` for the rest of the turn: the rules call it as the thing
    /// happens. In a game no card of which reads the flag it writes nothing, at the cost of
    /// one AND.
    #[inline]
    pub fn flag_turn(&mut self, t: &GameTable, flag: TurnFlag, player: Seat) {
        if t.can(flag.capability()) {
            self.trackers.turn_flags[player.index()] |= flag.bit();
        }
    }

    /// Whether `flag` is noted of `player` this turn. Never, in a game no card of which reads
    /// it.
    #[inline]
    pub fn turn_flagged(&self, flag: TurnFlag, player: Seat) -> bool {
        self.trackers.turn_flags[player.index()] & flag.bit() != 0
    }

    /// Notes `flag` of `player` for the rest of the game, as [`State::flag_turn`] notes a flag
    /// of the turn.
    #[inline]
    pub fn flag_game(&mut self, t: &GameTable, flag: GameFlag, player: Seat) {
        if t.can(flag.capability()) {
            let count = &mut self.trackers.game_spells_cast[player.index()];
            *count = (*count).max(L::Count::ONE);
        }
    }

    /// Whether `flag` is noted of `player` this game. Never, in a game no card of which reads
    /// it.
    #[inline]
    pub fn game_flagged(&self, flag: GameFlag, player: Seat) -> bool {
        match flag {
            GameFlag::CastSpellThisGame => !self.spells_cast_this_game(player).is_zero(),
        }
    }

    /// The number of spells this player has cast since the game began.
    #[inline]
    pub fn spells_cast_this_game(&self, player: Seat) -> L::Count {
        self.trackers.game_spells_cast[player.index()]
    }

    /// Counts a spell as it becomes cast. Returns `Full` when the count overflows.
    #[inline]
    pub fn record_spell_cast_game(&mut self, t: &GameTable, player: Seat) -> Result<(), Full> {
        if t.can(Capability::SpellsCastThisGame) {
            let count = &mut self.trackers.game_spells_cast[player.index()];
            *count = count.checked_add(L::Count::ONE).ok_or(Full::here())?;
        }
        Ok(())
    }

    /// Adds `colors` to the colors of the spells `player` cast this turn, as a spell of those
    /// colors becomes cast. Nothing, in a game without [`Capability::SpellColorsCast`].
    #[inline]
    pub fn note_colors_cast(&mut self, t: &GameTable, player: Seat, colors: Colors) {
        if t.can(Capability::SpellColorsCast) {
            let cast = &mut self.trackers.colors_cast[player.index()];
            *cast = cast.union(colors);
        }
    }

    /// The colors of the spells `player` cast this turn. None, in a game without
    /// [`Capability::SpellColorsCast`].
    #[inline]
    pub fn colors_cast(&self, player: Seat) -> Colors {
        self.trackers.colors_cast[player.index()]
    }
}

impl<L: Layout> Observation<'_, L> {
    /// How many times `player`'s `count` happened this turn. Every player knows: each spell
    /// was cast and each card drawn where all could see it happen, even when not which card
    /// was drawn.
    pub fn counted(&self, count: Count, player: Seat) -> L::Count {
        self.shown().counted(count, player)
    }

    /// Whether `tracker` is noted of the permanent in `slot`. Every player knows: what a tracker
    /// notes happened on the battlefield or the stack, where all could see it (see [CR 400.2]: "Public
    /// zones are zones in which all players can see the cards' faces").
    ///
    /// [CR 400.2]: https://yawgatog.com/resources/magic-rules/#R4002
    pub fn tracked(&self, tracker: Tracker, slot: L::Slot) -> bool {
        self.shown().tracked(tracker, slot)
    }
}

#[cfg(test)]
mod tests;
