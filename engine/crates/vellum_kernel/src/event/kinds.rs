//! The kinds of event that a card's abilities may react to, as typed 64-bit sets: what its
//! triggered abilities listen to ([`Listens`]) and what its static abilities replace
//! ([`Replaces`]).
//!
//! Implements: none. Indexes events by kind for trigger and replacement lookups.

use crate::layout::Layout;

use super::Event;

/// Why an object changed zones. Triggers and replacement effects read it ("dies", "is put
/// into a graveyard from anywhere", "is discarded").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    /// Played as a land (see CR 305.1).
    Play,
    /// Drawn (see CR 121.1).
    Draw,
    /// Discarded (see CR 701.9a).
    Discard,
    /// Discarded at random (see CR 701.9b).
    RandomDiscard,
    /// Destroyed (see CR 701.8a).
    Destroy,
    /// Sacrificed (see CR 701.21a).
    Sacrifice,
    /// A state-based action (see CR 704).
    StateBased,
    /// Exiled by an effect (see CR 701.13a).
    Exile,
    /// A token created on the battlefield (see CR 111.1).
    Created,
    /// Returned when an "until" exile ends (see CR 610.3).
    Return,
    /// Any other effect that puts an object into a zone.
    Effect,
    /// Put on the stack as it is cast (see CR 601.2a).
    Cast,
    /// Countered (see [CR 701.6a]).
    ///
    /// [CR 701.6a]: https://yawgatog.com/resources/magic-rules/#R7016a
    Counter,
    /// A spell resolving or failing to: a permanent spell entering the battlefield, an
    /// instant or sorcery put into its owner's graveyard (see CR 608.2n and see CR 608.3).
    Resolve,
    /// Milled from the top of a library (see CR 701.17a).
    Mill,
    /// A revealed companion enters the game through its special action (see CR 702.139c).
    Companion,
    /// Put into a zone from a hidden choice (see CR 101.4a).
    HiddenPick,
}

/// A kind of event a triggered ability can listen to (§6.4). A card's [`Listens`] has one
/// bit for each, so there may be up to 64.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EventKind {
    Enters,
    Attack,
    Damage,
    Step,
    Tokens,
    Cast,
    Dies,
    Discard,
    Draw,
    /// A permanent leaving the battlefield for any zone: matched, as "dies" is, before the
    /// permanents of the event move (see [CR 603.10a]).
    ///
    /// [CR 603.10a]: https://yawgatog.com/resources/magic-rules/#R60310a
    Leaves,
    /// No event: a state trigger, matched as state-based actions are checked (see [CR 603.8]):
    /// "Some triggered abilities trigger when a game state ... is true, rather than triggering
    /// when an event occurs."
    ///
    /// [CR 603.8]: https://yawgatog.com/resources/magic-rules/#R6038
    State,
    /// An object becoming the target of a spell or ability ([`crate::event::Event::Targeted`]).
    Targeted,
    /// A mutating creature spell merging with a creature ([`crate::event::Event::Mutated`]).
    Mutated,
    TurnedFaceUp,
    /// Lore added to the source of a chapter ability, matched by the lore placement procedure.
    Chapter,
    ClassLevel,
    /// A permanent becoming monstrous ([`crate::event::Event::BecomesMonstrous`]).
    BecomesMonstrous,
    Block,
    /// A player taking a designation ([`crate::event::Event::DesignationTaken`]).
    DesignationTaken,
    /// The creatures of one controller dealing combat damage to one player at once
    /// ([`crate::event::Event::CombatDamageBatch`]).
    CombatDamageBatch,
    /// A card put into a graveyard, from any zone (`vellum_card`'s
    /// `TriggerEvent::PutIntoGraveyard`): matched after the move.
    PutIntoGraveyard,
    /// A card leaving a graveyard for any zone (`vellum_card`'s `TriggerEvent::LeavesGraveyard`):
    /// matched, as "leaves the battlefield" is, before the cards of the event move (see
    /// [CR 603.10a]): "Some zone-change triggers look back in time. These are ... abilities
    /// that trigger when a card leaves a graveyard".
    ///
    /// [CR 603.10a]: https://yawgatog.com/resources/magic-rules/#R60310a
    LeavesGraveyard,
    /// One blocking pair of a declaration of blockers ([`crate::event::Event::Blocked`]): an
    /// attacking creature becoming blocked by one creature, and that creature blocking it.
    /// Raised only in a game whose cards listen to it, after the declaration is complete.
    Blocked,
    /// Counters of one kind removed from an object, in any zone
    /// ([`crate::event::Event::CountersRemoved`]), matched after the removal.
    CountersRemoved,
    /// A permanent or player being dealt damage ([`crate::event::Event::Damage`]), from the
    /// side of what was dealt it. No ability is classified under it yet.
    DealtDamage,
    /// A permanent becoming tapped ([`crate::event::Event::Tap`]).
    Tapped,
    /// A permanent becoming untapped ([`crate::event::Event::Untap`]).
    Untapped,
    /// A player gaining life ([`crate::event::Event::LifeGain`]). No ability is classified
    /// under it yet.
    LifeGained,
    /// A player losing life: to an effect or by paying it ([`crate::event::Event::LifeLoss`]),
    /// or to damage, which the rules match as such once for each noncombat damage event and
    /// once for all the combat damage of a step.
    LifeLost,
    /// A permanent being sacrificed: a zone change ([`crate::event::Event::ZoneChange`]) for
    /// [`Reason::Sacrifice`], matched before the permanent moves (see CR 603.10a). An exploit
    /// trigger is indexed under it too, though no zone change matches one.
    Sacrificed,
    /// A player cycling a card, typecycling and landcycling included: an event to be raised
    /// as such an ability is activated, only in a game whose cards listen to it. No ability
    /// is classified under it yet.
    Cycled,
    /// Counters put on an object ([`crate::event::Event::CountersAdded`]). No ability is
    /// classified under it yet.
    CountersPut,
    /// A player committing a crime: an event to be raised once for each spell or ability
    /// whose targets include an opponent, a permanent an opponent controls or a card in an
    /// opponent's graveyard, only in a game whose cards listen to it. No ability is
    /// classified under it yet.
    Crime,
    /// A copy of a spell put on the stack: an event to be raised only in a game whose cards
    /// listen to it. No ability is classified under it yet.
    SpellCopied,
    /// A permanent transforming: an event to be raised only in a game whose cards listen to
    /// it. No ability is classified under it yet.
    Transformed,
    /// The Ring tempting a player: an event to be raised only in a game whose cards listen
    /// to it. No ability is classified under it yet.
    RingTempted,
}

impl EventKind {
    const fn bit(self) -> u64 {
        1 << self as u8
    }
}

/// The [`EventKind`]s that a card's triggered abilities listen to, as one 64-bit mask, at
/// three levels: every card of the game ([`crate::GameTable::listens_any`]), the permanents
/// on the battlefield now ([`crate::State::listening`]) and the face of one card
/// ([`crate::Copiable::may_listen`]). A kind that no card listens to costs one AND.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Listens(u64);

impl Listens {
    pub const NONE: Listens = Listens(0);
    /// The kinds of event matched before a permanent leaves the battlefield: it dies, it
    /// leaves, and it is sacrificed (see CR 603.10a).
    pub const LEAVING: Listens =
        Listens(EventKind::Dies.bit() | EventKind::Leaves.bit() | EventKind::Sacrificed.bit());
    /// The kinds classified from events that [`Event::matched`] classifies as nothing, by
    /// [`Event::matched_secondary`]: the trigger matcher asks for them only in a game whose
    /// cards listen to one.
    pub const SECONDARY: Listens = Listens(
        EventKind::Tapped.bit()
            | EventKind::Untapped.bit()
            | EventKind::LifeGained.bit()
            | EventKind::LifeLost.bit()
            | EventKind::CountersPut.bit(),
    );

    /// The mask of one kind of event.
    #[inline]
    pub const fn event(kind: EventKind) -> Listens {
        Listens(kind.bit())
    }

    /// Whether it listens to events of `kind`.
    #[inline]
    pub const fn hears(self, kind: EventKind) -> bool {
        self.0 & Listens::event(kind).0 != 0
    }

    /// Whether it has any kind of `other`.
    #[inline]
    pub const fn intersects(self, other: Listens) -> bool {
        self.0 & other.0 != 0
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The kinds of either, for a `const`.
    #[must_use]
    #[inline]
    pub const fn union(self, other: Listens) -> Listens {
        Listens(self.0 | other.0)
    }
}

impl std::ops::BitOr for Listens {
    type Output = Listens;

    #[inline]
    fn bitor(self, other: Listens) -> Listens {
        Listens(self.0 | other.0)
    }
}

impl std::ops::BitOr<EventKind> for Listens {
    type Output = Listens;

    #[inline]
    fn bitor(self, kind: EventKind) -> Listens {
        self | Listens::event(kind)
    }
}

impl std::ops::BitOrAssign for Listens {
    #[inline]
    fn bitor_assign(&mut self, other: Listens) {
        self.0 |= other.0;
    }
}

/// A kind of event that a static ability can replace (see [CR 614.1]): "Some continuous effects
/// are replacement effects." A card's [`Replaces`] has one bit for each, so there may be up
/// to 62; the last two bits are [`Replaces::PROTECTION`] and
/// [`Replaces::PLAYER_RULE_CHANGE`].
///
/// [CR 614.1]: https://yawgatog.com/resources/magic-rules/#R6141
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ReplacementKind {
    /// Draws (`vellum_card`'s `Replaced::Draw`).
    Draw,
    /// Draws replaced by instructions the rules carry out (`vellum_rules`' `Instead::Instructions`),
    /// which may ask a player a question in the middle of a step. Each such card also has
    /// [`ReplacementKind::Draw`].
    DrawInstructions,
    /// An object being put into a zone (`vellum_card`'s `Replaced::PutInto`), or entering the
    /// battlefield (`Replaced::Enters`).
    Move,
    /// Damage (`vellum_card`'s `Replaced::Damage` and `Replaced::DamageTo`).
    Damage,
    /// A player beginning a turn (`vellum_card`'s `Replaced::BeginTurn`).
    BeginTurn,
    /// Token creation (`vellum_card`'s `Replaced::Tokens`).
    Tokens,
    /// Counters being put on a permanent (`vellum_card`'s `Replaced::Counters`).
    Counters,
    /// The number of cards a player would draw in one instruction (`Replaced::DrawOfAny`).
    DrawCount,
    /// A move replacement whose result can differ from another move replacement's of the same
    /// move, so the affected player may have to choose which applies: one that sends an object
    /// into exile with a counter, which can compete with one that exiles it without that
    /// counter, and a card's replacement of its own move into a graveyard by a shuffle into its
    /// owner's library (`vellum_card`'s `Replaced::ThisPutInto`), which can compete with one
    /// that exiles it instead. Each such card also has [`ReplacementKind::Move`].
    MoveChoice,
}

impl ReplacementKind {
    const fn bit(self) -> u64 {
        1 << self as u8
    }
}

/// What a card's static abilities do that the layers' pass over the battlefield collects:
/// the [`ReplacementKind`]s they replace, one fact that is no replacement,
/// [`Replaces::PLAYER_RULE_CHANGE`], and, at the state's level only, whether a permanent may
/// have protection ([`Replaces::PROTECTION`]). It has the same three levels as [`Listens`]: every card
/// of the game ([`crate::GameTable::replaces_any`]), the permanents on the battlefield now
/// ([`crate::State::replacing`]) and the face of one card
/// ([`crate::Copiable::may_replace`]). Kept apart from [`Listens`] so that the gate of a
/// replacement is its own AND, and the 64 trigger kinds keep every bit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Replaces(u64);

impl Replaces {
    pub const NONE: Replaces = Replaces(0);
    /// Not a replacement: a static ability of it changes a rule for players
    /// ([`crate::rule_changes::RuleKind::of_players`]). The layers' pass collects it with the
    /// replacement kinds, so it learns in the same read of each permanent whether any
    /// permanent changes a rule ([`crate::derive::Rederive::finish`]).
    pub const PLAYER_RULE_CHANGE: Replaces = Replaces(1 << 63);
    /// Not a replacement but a prevention effect: a continuous effect gave a permanent
    /// protection (see [CR 702.16e]): "Any damage that would be dealt by sources that have the
    /// stated quality to a permanent or player with protection is prevented." Only the state's
    /// level has it, set by the layers' pass when an effect that gives protection applied, so
    /// that damage, targets, blocks and attachments ask a permanent's protection only then.
    /// An effect that removed the protection again leaves it set, which costs those reads.
    ///
    /// [CR 702.16e]: https://yawgatog.com/resources/magic-rules/#R70216e
    pub const PROTECTION: Replaces = Replaces(1 << 62);
    /// Not a replacement: a permanent on the battlefield has a mana-changing ability
    /// ([`vellum_card::AbilityKind::ManaChange`]) that it has not lost. Collected in the layers'
    /// pass alongside replacements so checking for permanent mana changes stays one test.
    pub const MANA_CHANGE: Replaces = Replaces(1 << 61);

    /// The mask of one kind of replacement.
    #[inline]
    pub const fn kind(kind: ReplacementKind) -> Replaces {
        Replaces(kind.bit())
    }

    /// Whether it replaces events of `kind`.
    #[inline]
    pub const fn replaces(self, kind: ReplacementKind) -> bool {
        self.0 & Replaces::kind(kind).0 != 0
    }

    /// Whether it replaces any of the named kinds of events.
    #[inline]
    pub const fn replaces_any<const N: usize>(self, kinds: [ReplacementKind; N]) -> bool {
        let mut mask = 0;
        let mut index = 0;
        while index < N {
            mask |= kinds[index].bit();
            index += 1;
        }
        self.0 & mask != 0
    }

    /// Whether a static ability of it changes a rule for players.
    #[inline]
    pub const fn changes_player_rules(self) -> bool {
        self.0 & Replaces::PLAYER_RULE_CHANGE.0 != 0
    }

    /// Whether a permanent may have protection ([`Replaces::PROTECTION`]).
    #[inline]
    pub const fn protects(self) -> bool {
        self.0 & Replaces::PROTECTION.0 != 0
    }

    /// Whether a permanent may have a mana-changing ability ([`Replaces::MANA_CHANGE`]).
    #[inline]
    pub const fn has_mana_change(self) -> bool {
        self.0 & Replaces::MANA_CHANGE.0 != 0
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl std::ops::BitOr for Replaces {
    type Output = Replaces;

    #[inline]
    fn bitor(self, other: Replaces) -> Replaces {
        Replaces(self.0 | other.0)
    }
}

impl std::ops::BitOr<ReplacementKind> for Replaces {
    type Output = Replaces;

    #[inline]
    fn bitor(self, kind: ReplacementKind) -> Replaces {
        self | Replaces::kind(kind)
    }
}

impl std::ops::BitOrAssign for Replaces {
    #[inline]
    fn bitor_assign(&mut self, other: Replaces) {
        self.0 |= other.0;
    }
}

impl<L: Layout> Event<L> {
    /// The kind of event a trigger may listen to this as, or `None` if no trigger listens to
    /// it. A card discarded into a graveyard is a discard here and is put into the graveyard
    /// too ([`EventKind::PutIntoGraveyard`]), which `vellum_rules`' trigger matcher adds. A
    /// card leaving a graveyard is matched before it moves, not as this event.
    pub fn kind(&self) -> Option<EventKind> {
        self.matched().map(|matched| matched.kind())
    }
}

/// How a resolving effect changed a permanent's effective power and toughness.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Impact {
    Helpful,
    Harmful,
}
