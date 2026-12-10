//! The identifiers card definitions share with the game state: players' seats, zones, steps
//! and kinds of counter. This crate holds them and the kernel crate depends on it
//!.

use std::fmt;

/// A player's seat at the table, numbered from 0 in turn order: the first decklist's, the
/// second's, and so on, up to [`Seat::MAX`] players. A seat has no "other player": the rules
/// ask the state for a player's opponents, the next player in turn order and the defending
/// players (`vellum_kernel`'s contract, "Players").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Seat {
    #[default]
    P0,
    P1,
    P2,
    P3,
    P4,
    P5,
}

impl Seat {
    /// The most players a game may have.
    pub const MAX: usize = 6;

    /// Every seat, in order.
    pub const ALL: [Seat; Seat::MAX] = [Seat::P0, Seat::P1, Seat::P2, Seat::P3, Seat::P4, Seat::P5];

    /// The two seats of a two-player table. Only a caller that is two-player by definition
    /// may use it.
    pub const BOTH: [Seat; 2] = [Seat::P0, Seat::P1];

    /// The seat at `index`.
    ///
    /// # Panics
    ///
    /// If `index` is not below [`Seat::MAX`].
    pub const fn new(index: u8) -> Seat {
        match Seat::try_new(index) {
            Some(seat) => seat,
            None => panic!("a seat is 0 to 5"),
        }
    }

    /// The seat at `index`, if there is one.
    pub const fn try_new(index: u8) -> Option<Seat> {
        match index {
            0 => Some(Seat::P0),
            1 => Some(Seat::P1),
            2 => Some(Seat::P2),
            3 => Some(Seat::P3),
            4 => Some(Seat::P4),
            5 => Some(Seat::P5),
            _ => None,
        }
    }

    pub const fn get(self) -> u8 {
        self as u8
    }

    /// The index of this seat's entry in a per-player array.
    pub const fn index(self) -> usize {
        self as usize
    }
}

impl fmt::Display for Seat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.get().fmt(f)
    }
}

/// Where an object is. Objects in [`Zone::Nowhere`] are unused slots.
///
/// [`Zone::Merged`] is no zone of the rules: it is where the game keeps a card that is part of
/// a merged permanent other than the one in the permanent's own slot ([CR 731.2]): "That
/// permanent becomes a merged permanent represented by the card or copy that represented that
/// object in addition to any other components that were representing it." Such a card is on
/// the battlefield as part of that permanent and is in no battlefield list. It comes after
/// [`Zone::Nowhere`], so no [`ZoneSet`] holds it and no ability works there.
///
/// [CR 731.2]: https://yawgatog.com/resources/magic-rules/#R7312
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Zone {
    Library,
    Hand,
    Battlefield,
    Graveyard,
    Exile,
    Stack,
    #[default]
    Nowhere,
    Merged,
    /// The command zone ([CR 408.1]): "a game area reserved for certain specialized objects
    /// that have an overarching effect on the game". Kept after the zones with per-owner
    /// storage, since only a Commander game puts cards there.
    ///
    /// [CR 408.1]: https://yawgatog.com/resources/magic-rules/#R4081
    Command,
}

impl Zone {
    /// The index of the zone. Only the first [`Self::OWNED`] indices have per-owner storage.
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Zones with a membership bitboard per owner.
    pub const OWNED: usize = 5;

    /// [CR 400.2](https://yawgatog.com/resources/magic-rules/#R4002): "Graveyard, battlefield,
    /// stack, exile, ante, and command are public zones. ... Library and hand are hidden
    /// zones". A card that is part of a merged permanent is on the battlefield.
    pub fn is_public(self) -> bool {
        matches!(
            self,
            Zone::Battlefield
                | Zone::Graveyard
                | Zone::Exile
                | Zone::Stack
                | Zone::Merged
                | Zone::Command
        )
    }
}

/// A set of zones: those an ability works in ([CR 113.6]): "Abilities of an instant or sorcery
/// spell usually function only while that object is on the stack. Abilities of all other objects
/// usually function only while that object is on the battlefield."
///
/// [CR 113.6]: https://yawgatog.com/resources/magic-rules/#R1136
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ZoneSet(u8);

impl ZoneSet {
    pub const NONE: ZoneSet = ZoneSet(0);
    pub const BATTLEFIELD: ZoneSet = ZoneSet::of(Zone::Battlefield);
    pub const STACK: ZoneSet = ZoneSet::of(Zone::Stack);
    pub const HAND: ZoneSet = ZoneSet::of(Zone::Hand);
    pub const GRAVEYARD: ZoneSet = ZoneSet::of(Zone::Graveyard);
    pub const EXILE: ZoneSet = ZoneSet::of(Zone::Exile);
    /// Every zone an object can be in.
    pub const ALL: ZoneSet = ZoneSet((1 << Zone::Nowhere.index()) - 1);

    /// The set of one zone.
    pub const fn of(zone: Zone) -> ZoneSet {
        ZoneSet(1 << zone.index())
    }

    /// The zones of either set.
    #[must_use]
    pub const fn union(self, other: ZoneSet) -> ZoneSet {
        ZoneSet(self.0 | other.0)
    }

    /// The zones of this set that are not in `other`.
    #[must_use]
    pub const fn without(self, other: ZoneSet) -> ZoneSet {
        ZoneSet(self.0 & !other.0)
    }

    /// Whether `zone` is in the set.
    #[inline]
    pub const fn contains(self, zone: Zone) -> bool {
        self.0 & (1 << zone.index()) != 0
    }

    /// Whether every zone of `other` is in the set.
    pub const fn includes(self, other: ZoneSet) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The zones of the set, in the order [`Zone`] lists them.
    pub fn iter(self) -> impl Iterator<Item = Zone> {
        [
            Zone::Library,
            Zone::Hand,
            Zone::Battlefield,
            Zone::Graveyard,
            Zone::Exile,
            Zone::Stack,
        ]
        .into_iter()
        .filter(move |&zone| self.contains(zone))
    }
}

/// The steps of a turn ([CR 500.1](https://yawgatog.com/resources/magic-rules/#R5001)): "A
/// turn consists of five phases, in this order: beginning, precombat main, combat, postcombat
/// main, and ending."
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TurnStep {
    Untap,
    Upkeep,
    Draw,
    PrecombatMain,
    BeginningOfCombat,
    DeclareAttackers,
    DeclareBlockers,
    /// The first of two combat damage steps, which exists only when a creature in combat has
    /// first strike or double strike ([CR 510.4](https://yawgatog.com/resources/magic-rules/#R5104)).
    FirstStrikeDamage,
    CombatDamage,
    EndOfCombat,
    PostcombatMain,
    End,
    Cleanup,
}

impl TurnStep {
    /// The position of this step in [`Self::ALL`].
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Every step, in turn order.
    pub const ALL: [TurnStep; 13] = [
        TurnStep::Untap,
        TurnStep::Upkeep,
        TurnStep::Draw,
        TurnStep::PrecombatMain,
        TurnStep::BeginningOfCombat,
        TurnStep::DeclareAttackers,
        TurnStep::DeclareBlockers,
        TurnStep::FirstStrikeDamage,
        TurnStep::CombatDamage,
        TurnStep::EndOfCombat,
        TurnStep::PostcombatMain,
        TurnStep::End,
        TurnStep::Cleanup,
    ];
}

/// A phase that can be added to a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TurnPhase {
    Beginning,
    Main,
    Combat,
    Ending,
}

impl TurnPhase {
    /// The steps to schedule when this kind of phase is added.
    pub const fn steps(self) -> &'static [TurnStep] {
        use TurnStep::{
            BeginningOfCombat, Cleanup, CombatDamage, DeclareAttackers, DeclareBlockers, Draw, End,
            EndOfCombat, FirstStrikeDamage, PostcombatMain, Untap, Upkeep,
        };
        match self {
            Self::Beginning => &[Untap, Upkeep, Draw],
            Self::Main => &[PostcombatMain],
            Self::Combat => &[
                BeginningOfCombat,
                DeclareAttackers,
                DeclareBlockers,
                FirstStrikeDamage,
                CombatDamage,
                EndOfCombat,
            ],
            Self::Ending => &[End, Cleanup],
        }
    }

    /// The kind of phase that contains this step.
    pub const fn of(step: TurnStep) -> Self {
        match step {
            TurnStep::Untap | TurnStep::Upkeep | TurnStep::Draw => Self::Beginning,
            TurnStep::PrecombatMain | TurnStep::PostcombatMain => Self::Main,
            TurnStep::BeginningOfCombat
            | TurnStep::DeclareAttackers
            | TurnStep::DeclareBlockers
            | TurnStep::FirstStrikeDamage
            | TurnStep::CombatDamage
            | TurnStep::EndOfCombat => Self::Combat,
            TurnStep::End | TurnStep::Cleanup => Self::Ending,
        }
    }
}
