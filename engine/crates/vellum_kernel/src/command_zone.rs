//! The command zone and the commanders of a Commander game: which cards are commanders, which
//! cards are in the command zone, how many times each commander has been cast from there, and
//! how much combat damage each commander has dealt each player.
//!
//! All of it lives in [`Layout::Command`], which is `()` in [`crate::Small`]: a game of two
//! that has no commanders pays nothing for it. A table with commanders is never dealt in a
//! layout without the store ([`crate::Misfit::Commanders`]). The store is hashed only while
//! it holds a commander, so a game without one hashes as it did before the store.
//!
//! A commander starts the game in a slot of its owner's deck past the library's, the
//! `deck_len + i`th, so no shuffle, redeal or restart of the library moves its identity.
//!
//! Implements: CR 903.3, CR 903.4a, CR 903.4f, CR 903.6, CR 903.10a

use std::fmt::Debug;
use std::hash::{Hash, Hasher};

use crate::bitboard::Bitboard;
use crate::fit::Misfit;
use crate::ids::{Seat, SlotId};
use crate::invariants::{Violation, check};
use crate::layout::{Layout, Table};
use crate::object::Object;
use crate::players::seated_entries;
use crate::relayout::bits;
use crate::state::{State, Zone};
use crate::table::GameTable;

impl GameTable {
    /// The color identity of `player`'s commander as the mana kinds of its colors, a bit per
    /// [`vellum_card::ManaColor`], read from the table, where it was put before the game began
    /// ([CR 903.4a]): "Color identity is established before the game begins. If a rule or
    /// effect refers to the color identity of an object in the game represented by a card, it
    /// uses the color identity established for that card as the game began."
    ///
    /// A player with no commander has none ([CR 903.4f]): "If an ability refers to the colors or
    /// number of colors in a commander's color identity, that quality is undefined if that
    /// player doesn't have a commander. That part of the ability won't do anything." The answer
    /// is then empty, so an ability that adds mana of those colors adds none.
    ///
    /// [CR 903.4a]: https://yawgatog.com/resources/magic-rules/#R9034a
    /// [CR 903.4f]: https://yawgatog.com/resources/magic-rules/#R9034f
    #[cold]
    #[inline(never)]
    pub fn commander_identity(&self, player: Seat) -> u8 {
        self.commander_identities
            .get(player.index())
            .map_or(0, |identity| identity.0)
    }
}

/// How many commanders a player may have, and so how many casts each player's entry
/// counts: one, or two with partner (see CR 702.124a).
pub const COMMANDERS: usize = 2;

/// How many commanders a table can hold: [`COMMANDERS`] for each seat. A commander's ordinal,
/// its owner's seat times [`COMMANDERS`] plus its place among their commanders, indexes the
/// commander damage a player has been dealt.
const ORDINALS: usize = Seat::MAX * COMMANDERS;

/// What [`Layout::Command`] is: the command zone in a layout that has one, or nothing in
/// one that never holds a commander.
pub trait CommandStore<L: Layout>:
    Clone + Debug + Default + PartialEq + Eq + Hash + Send + Sync + 'static
{
    /// Whether the layout keeps commanders at all.
    const SUPPORTED: bool;

    /// The command zone, if the layout keeps one.
    fn get(&self) -> Option<&CommandZone<L>>;

    /// The command zone to write, if the layout keeps one.
    fn get_mut(&mut self) -> Option<&mut CommandZone<L>>;
}

/// [`crate::Small`]'s command zone: none. Every query answers "none", and a write is a
/// bug, since no table with commanders is dealt in `Small`.
impl<L: Layout> CommandStore<L> for () {
    const SUPPORTED: bool = false;

    #[inline]
    fn get(&self) -> Option<&CommandZone<L>> {
        None
    }

    #[inline]
    fn get_mut(&mut self) -> Option<&mut CommandZone<L>> {
        debug_assert!(
            false,
            "a layout with no command zone was asked to write one"
        );
        None
    }
}

/// [`crate::Large`]'s command zone, allocated as it is first written: as the deal puts the
/// first commander into it. A game without commanders, as most games in `Large` are, copies
/// and compares one pointer for it rather than the store's bitboards.
#[derive(Clone, Debug, Default)]
pub struct Lazy<L: Layout>(Option<Box<CommandZone<L>>>);

/// An empty store equals none.
impl<L: Layout> PartialEq for Lazy<L> {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => a == b,
            (Some(c), None) | (None, Some(c)) => **c == CommandZone::default(),
        }
    }
}

impl<L: Layout> Eq for Lazy<L> {}

/// As the store would: nothing while it has no commander, allocated or not.
impl<L: Layout> Hash for Lazy<L> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        if let Some(c) = &self.0 {
            c.hash(h);
        }
    }
}

impl<L: Layout> CommandStore<L> for Lazy<L> {
    const SUPPORTED: bool = true;

    #[inline]
    fn get(&self) -> Option<&CommandZone<L>> {
        self.0.as_deref()
    }

    #[inline]
    fn get_mut(&mut self) -> Option<&mut CommandZone<L>> {
        Some(self.0.get_or_insert_with(Box::default))
    }
}

/// The command zone of a game that keeps one.
///
/// - `commanders`: the cards designated as commanders, set at the deal and never changed.
///   Each is a card's slot, so a copy of a commander, which is another object in another
///   slot, is not a commander.
/// - `in_zone`: the cards in the command zone.
/// - `casts`: for each player, how many times each of their commanders has been cast from the
///   command zone, by the commander's place among the player's commanders in slot order.
/// - `returning`: the commanders put into a graveyard or exile since state-based actions last
///   asked their owners whether to put them into the command zone (see CR 903.9a).
/// - `damage`: for each player, the combat damage each commander has dealt them over the game,
///   by the commander's ordinal ([`ORDINALS`]). A player who has left the game keeps theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandZone<L: Layout> {
    commanders: Bitboard<L::Slot>,
    in_zone: Bitboard<L::Slot>,
    casts: L::PerPlayer<[u8; COMMANDERS]>,
    returning: Bitboard<L::Slot>,
    damage: L::PerPlayer<[u8; ORDINALS]>,
}

impl<L: Layout> Default for CommandZone<L> {
    fn default() -> Self {
        CommandZone {
            commanders: Bitboard::EMPTY,
            in_zone: Bitboard::EMPTY,
            casts: Table::filled([0; COMMANDERS]),
            returning: Bitboard::EMPTY,
            damage: Table::filled([0; ORDINALS]),
        }
    }
}

/// Nothing while the game has no commander, so such a game hashes as it did before the
/// store, and the returning commanders only while there are any.
impl<L: Layout> Hash for CommandZone<L> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        if !self.commanders.is_empty() {
            self.commanders.hash(h);
            self.in_zone.hash(h);
            self.casts.hash(h);
            if !self.returning.is_empty() {
                self.returning.hash(h);
            }
            self.damage.hash(h);
        }
    }
}

impl<L: Layout> CommandZone<L> {
    /// The same command zone in layout `M`, whose slots hold every commander
    /// ([`crate::State::fits`]).
    pub(crate) fn relayout<M: Layout>(&self) -> CommandZone<M> {
        CommandZone {
            commanders: bits(self.commanders),
            in_zone: bits(self.in_zone),
            casts: crate::relayout::per_player(&self.casts, |&c| c, || [0; COMMANDERS]),
            returning: bits(self.returning),
            damage: crate::relayout::per_player(&self.damage, |&d| d, || [0; ORDINALS]),
        }
    }
}

/// The command zone `from` in layout `M`. A layout without one is asked only for a game
/// with no commander ([`GameTable::fits`]).
pub(crate) fn relayout<L: Layout, M: Layout>(from: &L::Command) -> M::Command {
    let mut to = M::Command::default();
    if let Some(from) = from.get()
        && from != &CommandZone::default()
        && let Some(to) = to.get_mut()
    {
        *to = from.relayout();
    }
    to
}

impl<L: Layout> State<L> {
    /// Whether the layout keeps a command zone: false in [`crate::Small`], so a test of it
    /// compiles away there.
    pub const KEEPS_COMMAND_ZONE: bool = <L::Command as CommandStore<L>>::SUPPORTED;

    /// Whether the object in `slot` is a commander ([CR 903.3]): "This designation is not a
    /// characteristic of the object represented by the card; rather, it is an attribute of the
    /// card itself. The card retains this designation even when it changes zones."
    ///
    /// [CR 903.3]: https://yawgatog.com/resources/magic-rules/#R9033
    #[inline]
    pub fn is_commander(&self, slot: L::Slot) -> bool {
        self.command
            .get()
            .is_some_and(|c| c.commanders.contains(slot))
    }

    /// Whether the game has any commander: false, without a test, in a layout that keeps no
    /// command zone, and after one pointer test in a game of `Large` without commanders.
    #[inline]
    pub fn has_commanders(&self) -> bool {
        Self::KEEPS_COMMAND_ZONE && self.command.get().is_some_and(|c| !c.commanders.is_empty())
    }

    /// Whether the object in `slot` is in the command zone.
    #[inline]
    pub fn in_command_zone(&self, slot: L::Slot) -> bool {
        self.command.get().is_some_and(|c| c.in_zone.contains(slot))
    }

    /// Every card in the command zone, whoever owns it.
    #[inline]
    pub fn command_zone(&self) -> Bitboard<L::Slot> {
        self.command.get().map_or(Bitboard::EMPTY, |c| c.in_zone)
    }

    /// Whether any card is in the command zone: false in every game without commanders.
    #[inline]
    pub fn has_command_zone_cards(&self) -> bool {
        self.command.get().is_some_and(|c| !c.in_zone.is_empty())
    }

    /// `player`'s commanders, wherever they are.
    pub fn commanders_of(&self, player: Seat) -> Bitboard<L::Slot> {
        self.command.get().map_or(Bitboard::EMPTY, |c| {
            c.commanders
                .filter(|slot| self.object(slot).owner() == Some(player))
        })
    }

    /// How many times the commander in `slot` has been cast from the command
    /// zone (see CR 903.8): zero for an object that is no commander.
    pub fn casts(&self, slot: L::Slot) -> u8 {
        match (self.command.get(), self.commander_place(slot)) {
            (Some(c), Some((owner, place))) => c.casts[owner.index()][place],
            _ => 0,
        }
    }

    /// The commander in `slot`'s owner, and its place among their commanders in slot order.
    fn commander_place(&self, slot: L::Slot) -> Option<(Seat, usize)> {
        if !self.is_commander(slot) {
            return None;
        }
        let owner = self.object(slot).owner()?;
        let place = self
            .commanders_of(owner)
            .iter()
            .take_while(|&other| other != slot)
            .count();
        (place < COMMANDERS).then_some((owner, place))
    }

    /// How much combat damage the commander in `commander` has dealt `victim` over the game
    /// (see CR 903.10a): zero for an object that is no commander, such as a copy of one.
    pub fn commander_damage(&self, victim: Seat, commander: L::Slot) -> u8 {
        match (self.command.get(), self.commander_place(commander)) {
            (Some(c), Some((owner, place))) => {
                c.damage[victim.index()][owner.index() * COMMANDERS + place]
            }
            _ => 0,
        }
    }

    /// The most combat damage any one commander has dealt `victim` over the game, which
    /// [CR 903.10a] compares with 21: "A player who's been dealt 21 or more combat damage by
    /// the same commander over the course of the game loses the game."
    ///
    /// [CR 903.10a]: https://yawgatog.com/resources/magic-rules/#R90310a
    pub fn most_commander_damage(&self, victim: Seat) -> u8 {
        self.command.get().map_or(0, |c| {
            c.damage[victim.index()].iter().copied().max().unwrap_or(0)
        })
    }

    /// Records that the commander in `commander` dealt `victim` `n` combat damage (see
    /// CR 903.10a). A total past what a byte holds stays at its most, which is past any loss.
    /// Damage from an object that is no commander, such as a copy of one, is not recorded.
    #[cold]
    #[inline(never)]
    pub fn add_commander_damage(&mut self, victim: Seat, commander: L::Slot, n: u64) {
        let Some((owner, place)) = self.commander_place(commander) else {
            return;
        };
        if let Some(c) = self.command.get_mut() {
            let total = &mut c.damage[victim.index()][owner.index() * COMMANDERS + place];
            *total = total.saturating_add(u8::try_from(n).unwrap_or(u8::MAX));
        }
    }

    /// Records that the commander in `slot` was cast from the command zone (see CR 903.8). A
    /// count past what a byte holds stays at its most.
    #[cold]
    #[inline(never)]
    pub fn count_commander_cast(&mut self, slot: L::Slot) {
        let Some((owner, place)) = self.commander_place(slot) else {
            debug_assert!(false, "a commander cast from the command zone");
            return;
        };
        if let Some(c) = self.command.get_mut() {
            let casts = &mut c.casts[owner.index()][place];
            *casts = casts.saturating_add(1);
        }
    }

    /// Sets how many times the commander in `slot` has been cast from the command zone, for a
    /// game that begins part-way through (see CR 903.8). Nothing for an object that is no
    /// commander.
    #[cold]
    #[inline(never)]
    pub fn set_commander_casts(&mut self, slot: L::Slot, casts: u8) {
        let Some((owner, place)) = self.commander_place(slot) else {
            return;
        };
        if let Some(c) = self.command.get_mut() {
            c.casts[owner.index()][place] = casts;
        }
    }

    /// Sets how much combat damage the commander in `commander` has dealt `victim`, for a game
    /// that begins part-way through (see CR 903.10a). Nothing for an object that is no
    /// commander.
    #[cold]
    #[inline(never)]
    pub fn set_commander_damage(&mut self, victim: Seat, commander: L::Slot, damage: u8) {
        let Some((owner, place)) = self.commander_place(commander) else {
            return;
        };
        if let Some(c) = self.command.get_mut() {
            c.damage[victim.index()][owner.index() * COMMANDERS + place] = damage;
        }
    }

    /// Puts each seat's commanders into the command zone as the game is dealt ([CR 903.6]):
    /// "At the start of the game, each player puts their commander from their deck face up
    /// into the command zone. Then each player shuffles the remaining cards of their deck".
    /// Each takes the slot after its owner's library, which the deal has already shuffled
    /// without it. Face up in a public zone, every player knows it.
    ///
    /// [CR 903.6]: https://yawgatog.com/resources/magic-rules/#R9036
    #[cold]
    #[inline(never)]
    pub(crate) fn deal_commanders(&mut self, t: &GameTable) {
        for player in self.seated().in_seat_order() {
            let first = t.deck_len(player);
            for (i, card) in t.commander::<L::Card>(player).enumerate() {
                let slot = L::Slot::deck(player, first + i);
                *self.object_mut(slot) = Object {
                    card,
                    zone: Zone::Command,
                    owner: Some(player),
                    base_controller: player,
                    ..Object::EMPTY
                };
                let Some(c) = self.command.get_mut() else {
                    return;
                };
                c.commanders.insert(slot);
                c.in_zone.insert(slot);
                for known in seated_entries(self.seated(), &mut self.knowledge) {
                    known.insert(slot);
                }
            }
        }
    }

    /// The commanders put into a graveyard or exile whose owners state-based actions have not
    /// yet asked whether to put them into the command zone (see [CR 903.9a]): "If a commander is in
    /// a graveyard or in exile and that object was put into that zone since the last time
    /// state-based actions were checked, its owner may put it into the command zone."
    ///
    /// [CR 903.9a]: https://yawgatog.com/resources/magic-rules/#R9039a
    #[inline]
    pub fn commanders_returning(&self) -> Bitboard<L::Slot> {
        self.command.get().map_or(Bitboard::EMPTY, |c| c.returning)
    }

    /// Whether any commander waits for its owner's answer (see CR 903.9a)
    /// ([`State::commanders_returning`]): false in every game without commanders, and in
    /// [`crate::Small`] without a test.
    #[inline]
    pub fn has_commanders_returning(&self) -> bool {
        Self::KEEPS_COMMAND_ZONE && self.command.get().is_some_and(|c| !c.returning.is_empty())
    }

    /// The owner of the commander in `slot` has been asked whether to put it into the command
    /// zone ([`State::commanders_returning`]), and it waits no longer.
    #[cold]
    #[inline(never)]
    pub fn settle_commander_return(&mut self, slot: L::Slot) {
        if let Some(c) = self.command.get_mut() {
            c.returning.remove(slot);
        }
    }

    /// Notes where the object in `slot` went, if it is a commander ([`State::move_object`]):
    /// into a graveyard or exile, it waits for its owner's answer
    /// ([`State::commanders_returning`]); anywhere else, it is a new object that was not put
    /// there (see CR 400.7), and waits no longer.
    #[inline]
    pub(crate) fn note_commander_moved(&mut self, slot: L::Slot, to: Zone) {
        if self.is_commander(slot) {
            self.note_returning(slot, matches!(to, Zone::Graveyard | Zone::Exile));
        }
    }

    #[cold]
    #[inline(never)]
    fn note_returning(&mut self, slot: L::Slot, returning: bool) {
        if let Some(c) = self.command.get_mut() {
            if returning {
                c.returning.insert(slot);
            } else {
                c.returning.remove(slot);
            }
        }
    }

    /// The card in `slot` enters the command zone ([`State::move_object`]).
    #[cold]
    #[inline(never)]
    pub(crate) fn enter_command_zone(&mut self, slot: L::Slot) {
        if let Some(c) = self.command.get_mut() {
            c.in_zone.insert(slot);
        }
    }

    /// The card in `slot` leaves the command zone ([`State::move_object`]).
    #[cold]
    #[inline(never)]
    pub(crate) fn leave_command_zone(&mut self, slot: L::Slot) {
        if let Some(c) = self.command.get_mut() {
            c.in_zone.remove(slot);
        }
    }

    /// Whether layout `M` holds this game's command zone: one without the store holds only a
    /// game with no commander.
    pub(crate) fn command_fits<M: Layout>(&self) -> Result<(), Misfit> {
        if !M::Command::SUPPORTED && self.command.get().is_some_and(|c| !c.commanders.is_empty()) {
            return Err(Misfit::Commanders);
        }
        Ok(())
    }

    /// The command zone's invariants: its cards are exactly the objects whose zone is the
    /// command zone, every commander is a card of its owner's deck slots, and a game whose
    /// table has no commander has none.
    pub(crate) fn check_command_zone(&self, t: &GameTable) -> Result<(), Violation> {
        let Some(c) = self.command.get() else {
            return Ok(());
        };
        let mut in_zone = Bitboard::EMPTY;
        for slot in L::Slot::all() {
            if self.object(slot).zone() == Zone::Command {
                in_zone.insert(slot);
            }
        }
        check(
            in_zone == c.in_zone,
            "the command zone disagrees with the objects in it",
            None,
        )?;
        check(
            c.returning.iter().all(|slot| {
                c.commanders.contains(slot)
                    && matches!(self.object(slot).zone(), Zone::Graveyard | Zone::Exile)
            }),
            "a returning commander that is no commander in a graveyard or exile",
            None,
        )?;
        let dealt = self
            .seated()
            .in_seat_order()
            .map(|p| t.commander::<L::Card>(p).len())
            .sum::<usize>();
        check(
            c.commanders.count() as usize == dealt,
            "the commanders disagree with the table's",
            None,
        )
    }
}
