//! Mana that remembers: mana a player's pool holds with a restriction on what it may be spent
//! on and a rider it gives the spell it pays for (see [CR 106.6]): "Some spells or abilities that
//! produce mana restrict how that mana can be spent, have an additional effect that affects the
//! spell or ability that mana is spent on, or create a delayed triggered ability (see rule
//! 603.7a) that triggers when that mana is spent. This doesn't affect the mana's type."
//!
//! A card says the restriction as data (`vellum_card`'s [`ManaRestriction`]), and a game numbers
//! those its cards name ([`RestrictionId`]) as its table is built, as it numbers rule changes. A
//! pool entry ([`RememberedMana`]) keeps the restriction's number, the mana's kind and what the
//! restriction reads of the mana's source, captured as the mana is made: the source may be gone
//! by the time the mana is spent. A game whose cards make no such mana
//! ([`crate::table::Capability::RemembersMana`]) never has an entry, and its pools are six
//! counts.
//!
//! [CR 106.6]: https://yawgatog.com/resources/magic-rules/#R1066
//!
//! Implements: none. Stores mana with the restrictions and source data the rules use.

use vellum_card::{Ability, CardDef, ManaColor, ManaRestriction};

use crate::chosen::ANOTHER;
use crate::event::Event;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Number, Queue, Small};
use crate::object::ObjectRef;
use crate::state::State;
use crate::table::GameTable;

/// The entries of mana that remembers one player's pool holds in [`Small`]. A fifth is
/// [`Full`], which stalls the game into [`crate::Large`], whose pool grows.
pub const REMEMBERED_MANA: usize = 4;

/// The number of a mana restriction in a game: its place among those the game's cards name, in
/// order of first appearance ([`crate::GameTable::restriction`]). The high bit
/// ([`RestrictionId::UNTIL_END_OF_COMBAT`]) flags an entry that marks mana kept until end of
/// combat, and the reserved number [`RestrictionId::NONE`] is no restriction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RestrictionId(u8);

impl RestrictionId {
    /// No spending restriction: the number no restriction of a game is given ([`number`]
    /// numbers below it).
    pub const NONE: RestrictionId = RestrictionId(0x7F);

    /// The flag of an entry that marks one mana of the pool's own counts that its player
    /// doesn't lose as the steps of combat end ([`State::add_kept_mana`]).
    pub const UNTIL_END_OF_COMBAT: u8 = 0x80;

    /// The restriction of a marker of mana kept until end of combat: none, flagged.
    pub const KEPT_UNTIL_END_OF_COMBAT: RestrictionId =
        RestrictionId(Self::NONE.0 | Self::UNTIL_END_OF_COMBAT);

    #[inline]
    pub fn index(self) -> usize {
        usize::from(self.0 & !Self::UNTIL_END_OF_COMBAT)
    }

    /// Whether the entry marks mana kept until end of combat.
    #[inline]
    pub const fn until_end_of_combat(self) -> bool {
        self.0 & Self::UNTIL_END_OF_COMBAT != 0
    }
}

/// One mana a pool holds that remembers what it may be spent on (see CR 106.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RememberedMana<L: Layout = Small> {
    /// Its kind: the restriction doesn't change it (see CR 106.6).
    pub color: ManaColor,
    /// What it may be spent on, and what it does to the spell it pays for.
    pub restriction: RestrictionId,
    /// The creature type its source had chosen as it made the mana, by the game's number of
    /// it ([`crate::chosen::ChosenValue::number`]), or [`ANOTHER`] for a type no card of the
    /// game names or a source that had chosen none: read only by a restriction to spells of
    /// the chosen type.
    pub chosen_type: u8,
    /// The card of the permanent that made it: the source of the rider's effect.
    pub source: L::Card,
}

/// The value a fixed-capacity queue fills its unused room with, never read.
impl<L: Layout> Default for RememberedMana<L> {
    fn default() -> Self {
        RememberedMana {
            color: ManaColor::Colorless,
            restriction: RestrictionId::default(),
            chosen_type: ANOTHER,
            source: L::Card::default(),
        }
    }
}

impl<L: Layout> RememberedMana<L> {
    /// The value a restriction to "the chosen type" reads when the source chose no creature
    /// type: one no spell has but by having every creature type.
    pub const NO_TYPE: u8 = ANOTHER;
}

/// The mana restrictions the cards of one game name, numbered in order of first appearance. A
/// restriction is the one written at its address, as a rule change is.
pub(crate) fn number(defs: &[&'static CardDef]) -> Vec<&'static ManaRestriction> {
    let mut list: Vec<&'static ManaRestriction> = Vec::new();
    let named = defs
        .iter()
        .flat_map(|def| def.faces)
        .flat_map(|face| face.abilities.iter().chain(face.grants))
        .filter_map(Ability::spend);
    for restriction in named {
        if !list.iter().any(|&r| std::ptr::eq(r, restriction)) {
            list.push(restriction);
        }
    }
    // Those that may also pay for abilities first, so that a payment for an ability can say
    // which accept its source in a bit each of a word (`vellum_rules`' `Paying`).
    list.sort_by_key(|r| r.abilities.is_none());
    assert!(
        list.iter().filter(|r| r.abilities.is_some()).count() <= 32,
        "a game has at most 32 mana restrictions that pay for abilities"
    );
    assert!(
        list.len() < usize::from(RestrictionId::NONE.0),
        "a game numbers its mana restrictions below the flag and the reserved NONE"
    );
    list
}

impl GameTable {
    /// The mana restriction the game numbered `id`.
    #[inline]
    pub fn restriction(&self, id: RestrictionId) -> &'static ManaRestriction {
        self.restrictions[id.index()]
    }

    /// All mana restrictions named by the game's cards.
    #[inline]
    pub fn restrictions(&self) -> &[&'static ManaRestriction] {
        &self.restrictions
    }

    /// The number of `restriction` in the game, if a card of it names it.
    #[inline]
    pub fn restriction_id(&self, restriction: &'static ManaRestriction) -> Option<RestrictionId> {
        let at = (self.restrictions.iter()).position(|&r| std::ptr::eq(r, restriction))?;
        Some(RestrictionId(u8::try_from(at).expect("numbered in a byte")))
    }
}

impl<L: Layout> State<L> {
    /// Adds one mana made by `source` to the player's pool (see CR 106.4: "When an effect
    /// instructs a player to add mana, that mana goes into a player's mana pool."). The entry
    /// keeps the mana's spending restriction (see CR 106.6).
    ///
    /// # Errors
    ///
    /// [`Full`] when the pool holds as many entries as [`Small`] keeps.
    #[inline]
    pub fn add_remembered_mana(
        &mut self,
        player: Seat,
        source: Option<ObjectRef<L>>,
        mana: RememberedMana<L>,
    ) -> Result<Event<L>, Full> {
        debug_assert!(!mana.restriction.until_end_of_combat(), "a restricted mana");
        // Before the markers of kept mana, which stay last ([`crate::Player::remembered_mana`]).
        let pool = &mut self.player_mut(player).remembered;
        let at = restricted_len(pool.as_slice());
        pool.insert(at, mana)?;
        Ok(Event::Mana {
            player,
            source,
            color: mana.color,
            amount: L::Mana::ONE,
            restricted: true,
        })
    }

    /// Adds `amount` mana of `color` made by `source` to the player's pool, which they don't
    /// lose as the steps of combat end (see [CR 702.189a]): "Until end of combat, you don't lose
    /// this mana as steps and phases end." The mana is in the pool's counts, as any mana is,
    /// and pays for anything. One marker entry per mana, flagged
    /// [`RestrictionId::UNTIL_END_OF_COMBAT`] and kept after the pool's restricted entries,
    /// says how much of it [`State::empty_mana_pools`] keeps.
    ///
    /// [CR 702.189a]: https://yawgatog.com/resources/magic-rules/#R702189a
    ///
    /// # Errors
    ///
    /// [`Full`] when the markers don't fit beside the pool's entries in [`Small`], or the
    /// amount overflows the pool's count.
    #[cold]
    #[inline(never)]
    pub fn add_kept_mana(
        &mut self,
        player: Seat,
        source: Option<ObjectRef<L>>,
        color: ManaColor,
        amount: u64,
    ) -> Result<Event<L>, Full> {
        // A marker has no rider, so nothing reads its source.
        let marker = RememberedMana {
            color,
            restriction: RestrictionId::KEPT_UNTIL_END_OF_COMBAT,
            chosen_type: ANOTHER,
            source: L::Card::default(),
        };
        for _ in 0..amount {
            self.player_mut(player).remembered.push(marker)?;
        }
        let amount = L::Mana::try_from_u64(amount).ok_or(Full::here())?;
        self.add_mana(player, source, color, amount)
    }

    /// Spends the mana that remembers at `index` in a player's pool (see CR 106.4), returning it:
    /// the entries after it move up one.
    #[inline]
    pub fn spend_remembered_mana(&mut self, player: Seat, index: usize) -> RememberedMana<L> {
        self.player_mut(player).remembered.remove(index)
    }
}

/// How many entries of `pool` are mana that remembers: those before the markers of kept mana,
/// which are last.
#[inline]
pub(crate) fn restricted_len<L: Layout>(pool: &[RememberedMana<L>]) -> usize {
    let mut n = pool.len();
    while n > 0 && pool[n - 1].restriction.until_end_of_combat() {
        n -= 1;
    }
    n
}
