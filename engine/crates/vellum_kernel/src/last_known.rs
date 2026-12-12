//! Last-known information: what a permanent that left the battlefield was as it last existed
//! there, kept for the abilities that look back in time at it (see [CR 603.10a]): "Some
//! zone-change triggers look back in time. These are leaves-the-battlefield abilities". For
//! those, see [CR 603.10] says, "the game “looks back in time” to determine if those abilities
//! trigger, using the existence of those abilities and the appearance of objects immediately
//! prior to the event."
//!
//! Implements: none. Stores snapshots requested by the rules.
//!
//! Each row is keyed by the [`ObjectRef`] that left or phased out. A new incarnation is a new
//! object (see [CR 400.7]). The rules record a row when a trigger looks back at a leaving
//! permanent, an unresolved ability can copy its departing source ([`State::record_last_known`]),
//! or a source with deathtouch, infect or wither stops being available
//! ([`State::record_damage_source`], see CR 702.2e). A waiting trigger, stack entry or delayed trigger reads a row by the
//! object it names ([`State::last_known`]). Rows that none of them name are forgotten between
//! priorities ([`State::forget_last_known`]).
//!
//! A second, smaller table keeps what a spell was as it left the stack without resolving,
//! for abilities that copy it or read what it was ([`DepartedSpell`]).
//!
//! [CR 603.10a]: https://yawgatog.com/resources/magic-rules/#R60310a
//! [CR 603.10]: https://yawgatog.com/resources/magic-rules/#R60310
//! [CR 400.7]: https://yawgatog.com/resources/magic-rules/#R4007

use vellum_card::{Keywords, Zone};

use crate::bitboard::Bitboard;
use crate::counters::Counters;
use crate::fixed::Full;
use crate::invariants::{Violation, check};
use crate::layout::{Layout, Queue, Small};
use crate::object::{Derived, ObjectRef};
use crate::query::Copiable;
use crate::reference::{Permanent, Spell};
use crate::state::{StackEntry, State};
use crate::table::{Capability, GameTable};

/// The rows a [`Small`] game holds: a sweeper that kills more creatures with abilities that
/// look back than this stalls the game into [`crate::Large`], whose table grows.
pub const LAST_KNOWN: usize = 16;

/// A permanent's last layer results, field counters, token status, copiable values and
/// attachment. For a source recorded outside the battlefield, the characteristics reflect
/// the effects that applied to it in that zone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LastKnown<L: Layout = Small> {
    /// The object that left its zone or phased out.
    pub object: ObjectRef<L>,
    pub derived: Derived<L>,
    pub counters: Counters<L>,
    /// Whether it was a token and was saddled.
    pub flags: KnownFlags,
    pub copiable: Copiable<L>,
    pub attached_to: Option<ObjectRef<L>>,
}

/// What else a [`LastKnown`] row says of the permanent, a bit each in one byte: the byte a
/// `bool` of whether it was a token took, which it hashes as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KnownFlags(u8);

impl KnownFlags {
    pub const NONE: KnownFlags = KnownFlags(0);
    /// It was a token.
    pub const TOKEN: KnownFlags = KnownFlags(1 << 0);
    /// It was saddled (see CR 702.171b), which the rulings of a saddled Mount's attack
    /// trigger read from a Mount that has left the battlefield.
    pub const SADDLED: KnownFlags = KnownFlags(1 << 1);

    /// Whether every flag of `other` is set.
    #[inline]
    #[must_use]
    pub const fn contains(self, other: KnownFlags) -> bool {
        self.0 & other.0 == other.0
    }

    /// The flags of both.
    #[inline]
    #[must_use]
    pub const fn union(self, other: KnownFlags) -> KnownFlags {
        KnownFlags(self.0 | other.0)
    }

    /// `flag` if `on`, else none.
    #[inline]
    #[must_use]
    pub const fn when(on: bool, flag: KnownFlags) -> KnownFlags {
        if on { flag } else { KnownFlags::NONE }
    }
}

impl<L: Layout> LastKnown<L> {
    /// Whether it was a token.
    #[inline]
    pub fn is_token(&self) -> bool {
        self.flags.contains(KnownFlags::TOKEN)
    }

    /// Whether it was saddled (see CR 702.171b).
    #[inline]
    pub fn is_saddled(&self) -> bool {
        self.flags.contains(KnownFlags::SADDLED)
    }

    /// Whether two rows say the same of the objects they are about, whichever those are:
    /// two triggers of one ability on two such objects are alike in what they read.
    #[inline]
    pub fn alike(&self, other: &LastKnown<L>) -> bool {
        LastKnown {
            object: other.object,
            ..*self
        } == *other
    }
}

/// The rows of [`DepartedSpell`] a [`Small`] game holds: more spells than this leaving the
/// stack at once while abilities that copy them wait stalls the game into [`crate::Large`].
pub const DEPARTED_SPELLS: usize = 2;

/// What a spell was as it last existed on the stack, kept as it left without resolving
/// (countered, bounced, exiled) while an ability that copies it or reads its mana value
/// or types waits or is on the stack. That ability reads this snapshot
/// (see [CR 113.7a]): "Once activated or triggered, an ability exists on the stack
/// independently of its source." see [CR 608.2h]: "If an effect requires information from the
/// game (such as the number of creatures on the battlefield), the answer is determined only
/// once, when the effect is applied. If the effect requires information from a specific
/// object, including the source of the ability itself, the effect uses the current
/// information of that object if it's in the public zone it was expected to be in; if it's
/// no longer in that zone, or if the effect has moved it from a public zone to a hidden zone,
/// the effect uses the object's last known information." The entry holds what a copy takes
/// besides the copiable values (see [CR 707.10]): its card, face, targets, X and casting options
/// paid. Its object is no longer current.
///
/// [CR 113.7a]: https://yawgatog.com/resources/magic-rules/#R1137a
/// [CR 608.2h]: https://yawgatog.com/resources/magic-rules/#R6082h
/// [CR 707.10]: https://yawgatog.com/resources/magic-rules/#R70710
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DepartedSpell<L: Layout = Small> {
    pub entry: StackEntry<L>,
    pub copiable: Copiable<L>,
    /// The spell's card types, including continuous effects, if a cast trigger can read them.
    pub types: vellum_card::Types,
    /// The modes announced as the spell was cast (see CR 707.10).
    pub modes: vellum_card::ModePicks,
    /// The damage shares announced as the spell was cast (see CR 707.10).
    pub damage_shares: crate::stack::DamageShares<L>,
}

impl<L: Layout> std::hash::Hash for DepartedSpell<L> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.entry.hash(h);
        self.copiable.hash(h);
        self.types.hash(h);
        self.modes.hash(h);
        if !self.damage_shares.is_empty() {
            self.damage_shares.hash(h);
        }
    }
}

impl Copy for DepartedSpell<Small> {}

/// The capabilities under which a departing object's last known information may be needed
/// ([`State::record_departing_sources`]).
const DEPARTING_SOURCES: [Capability; 3] = [
    Capability::Deathtouch,
    Capability::DamageKeywords,
    Capability::Hexproof,
];

impl<L: Layout> State<L> {
    /// The snapshot of `object` kept when it left its zone or phased out.
    #[inline]
    pub fn last_known(&self, object: ObjectRef<L>) -> Option<&LastKnown<L>> {
        self.last_known.iter().find(|row| row.object == object)
    }

    /// The rows of last-known information, in the order they were written.
    #[inline]
    pub fn last_known_rows(&self) -> &[LastKnown<L>] {
        self.last_known.as_slice()
    }

    /// Keeps the last-known information of a permanent about to leave the battlefield.
    /// Pass a permanent just checked against this state, with up-to-date layer results.
    /// A second ability looking back at the same permanent uses the same row.
    pub fn record_last_known(&mut self, permanent: Permanent<L>) -> Result<(), Full> {
        debug_assert!(
            !self.flags.derived_dirty,
            "last-known information with stale layers"
        );
        self.save_last_known(permanent.into(), *self.derived(permanent.slot()))
    }

    /// Records what the objects in `slots`, about to move, may still be asked once they have:
    /// a damage source's deathtouch, infect or wither ([`State::record_damage_source`]) in a
    /// game with one of those, and an ability source's colors for hexproof from them
    /// ([`State::record_target_source`]) in a game with hexproof. A game with none of them pays
    /// one test.
    #[inline]
    pub fn record_departing_sources(
        &mut self,
        t: &GameTable,
        slots: impl Iterator<Item = L::Slot>,
    ) -> Result<(), Full> {
        if !t.can_any(DEPARTING_SOURCES) {
            return Ok(());
        }
        self.record_each_departing_source(t, slots)
    }

    #[cold]
    #[inline(never)]
    fn record_each_departing_source(
        &mut self,
        t: &GameTable,
        slots: impl Iterator<Item = L::Slot>,
    ) -> Result<(), Full> {
        for slot in slots {
            if t.can_either(Capability::Deathtouch, Capability::DamageKeywords) {
                self.record_damage_source(t, slot)?;
            }
            if t.can(Capability::Hexproof) {
                self.record_target_source(t, slot)?;
            }
        }
        Ok(())
    }

    /// Records a damage source with deathtouch, infect or wither before a move or phase-out
    /// makes its current keywords unavailable: each of them is read from the source's last
    /// known information once it has left (see CR 702.2e, see CR 702.80b, see CR 702.90d). A source
    /// with none of them needs no row.
    #[cold]
    #[inline(never)]
    pub fn record_damage_source(&mut self, t: &GameTable, slot: L::Slot) -> Result<(), Full> {
        let o = self.object(slot);
        if o.zone() == Zone::Nowhere || o.is_phased_out() {
            return Ok(());
        }
        let keywords = self.keywords(t, slot);
        if !keywords.intersects(Keywords::DEATHTOUCH.union(Keywords::DAMAGE_AS_COUNTERS)) {
            return Ok(());
        }
        self.record_source(t, slot, keywords)
    }

    /// Remembers a departing source of an ability whose targets may have hexproof from
    /// its colors. The source may be named by a trigger waiting for its targets, as well
    /// as an ability already on the stack (see CR 608.2b).
    #[cold]
    #[inline(never)]
    pub fn record_target_source(&mut self, t: &GameTable, slot: L::Slot) -> Result<(), Full> {
        let source = Some(self.object_ref(slot));
        if self
            .stack()
            .iter()
            .any(|entry| entry.source() == source && !entry.targets.is_empty())
            || self
                .triggers()
                .iter()
                .any(|pending| pending.of.source == source)
            || self
                .delayed()
                .iter()
                .any(|delayed| delayed.of.source == source)
        {
            self.record_source(t, slot, self.keywords(t, slot))?;
        }
        Ok(())
    }

    fn record_source(
        &mut self,
        t: &GameTable,
        slot: L::Slot,
        keywords: Keywords,
    ) -> Result<(), Full> {
        if let Some(permanent) = self.permanent_at(slot) {
            self.record_last_known(permanent)
        } else {
            let characteristics = self.elsewhere(t, slot);
            self.save_last_known(
                self.object_ref(slot),
                Derived {
                    keywords,
                    power: self.power(t, slot),
                    toughness: self.toughness(t, slot),
                    types: characteristics.types,
                    supertypes: characteristics.supertypes,
                    subtypes: characteristics.subtypes,
                    colors: characteristics.colors,
                    controller: self.controller(slot),
                    ..Derived::default()
                },
            )
        }
    }

    fn save_last_known(&mut self, object: ObjectRef<L>, derived: Derived<L>) -> Result<(), Full> {
        let slot = object.slot;
        if self.last_known(object).is_some() {
            return Ok(());
        }
        let o = self.object(slot);
        // The abilities other objects granted it are bits naming rows of the table of grants,
        // which the layers write again once it has left, so the row keeps none: no ability
        // that looks back reads a granted ability (the card table refuses a granted one that
        // would, `listener::read_when_granted`).
        let derived = Derived {
            granted: Default::default(),
            ..derived
        };
        let row = LastKnown {
            object,
            derived,
            counters: o.counters,
            flags: KnownFlags::when(o.is_token(), KnownFlags::TOKEN).union(self.known_marks(slot)),
            copiable: self.copiable(slot),
            attached_to: o.attached_to.map(|to| self.object_ref(to)),
        };
        self.last_known.push(row)
    }

    /// The statuses of the permanent in `slot` a row keeps: whether it is saddled. With no
    /// marked permanent in the game, one AND ([`State::marks`]).
    #[inline]
    fn known_marks(&self, slot: L::Slot) -> KnownFlags {
        let saddled = self
            .marks(slot)
            .contains(crate::memos::ObjectMarks::SADDLED);
        KnownFlags::when(saddled, KnownFlags::SADDLED)
    }

    /// What `spell`, a spell that left the stack without resolving, was there, if an ability
    /// that reads it was waiting or on the stack as it left ([`DepartedSpell`]).
    #[inline]
    pub fn departed_spell(&self, spell: ObjectRef<L>) -> Option<&DepartedSpell<L>> {
        (self.departed_spells.iter()).find(|row| row.entry.spell() == Some(spell))
    }

    /// The rows of [`DepartedSpell`], in the order they were written.
    #[inline]
    pub fn departed_spells(&self) -> &[DepartedSpell<L>] {
        self.departed_spells.as_slice()
    }

    /// Keeps `entry`, a spell's, just taken off the stack while its card is still in the stack
    /// zone, when a waiting trigger or a stack entry can read its characteristics after it
    /// leaves. Only a game with an ability that reads a departed spell needs a snapshot.
    pub(crate) fn keep_departed_spell(
        &mut self,
        t: &GameTable,
        spell: Spell<L>,
        entry: &StackEntry<L>,
        damage_shares: crate::stack::DamageShares<L>,
    ) -> Result<(), Full> {
        if !t.can_either(
            Capability::ReadsDepartedSpell,
            Capability::ReadsDepartedTriggeringSpell,
        ) {
            return Ok(());
        }
        let own = t.can(Capability::ReadsDepartedSpell);
        let triggering = t.can(Capability::ReadsDepartedTriggeringSpell);
        let object = Some(spell.into());
        let named =
            self.triggers.iter().any(|tr| {
                (own && tr.of.source == object) || (triggering && tr.info.object == object)
            }) || self.stack.iter().any(|entry| {
                (own && entry.source() == object)
                    || (triggering && entry.info().is_some_and(|info| info.object == object))
            });
        if !named {
            return Ok(());
        }
        let row = DepartedSpell {
            entry: entry.clone(),
            copiable: self.copiable(spell.slot()),
            damage_shares,
            modes: if t.can(Capability::ModalSpells) {
                self.spell_modes(spell.slot())
            } else {
                vellum_card::ModePicks::default()
            },
            types: if triggering {
                self.types(t, spell.slot())
            } else {
                vellum_card::Types::NONE
            },
        };
        self.departed_spells.push(row)
    }

    /// Repairs the ability targets of the kept spells after the stack entry at `removed` left
    /// from below the top, as for the entries above it: each kept spell's targets named only
    /// places below where it was.
    pub(crate) fn repair_departed_targets(&mut self, removed: usize) {
        for row in self.departed_spells.as_mut_slice() {
            for target in row.entry.targets.as_mut_slice() {
                *target = target.after_removal(removed);
            }
        }
    }

    /// Forgets the rows that no waiting trigger, stack entry or delayed trigger names, and
    /// the kept spells no waiting trigger or stack entry names: the rules call it
    /// as a player would receive priority, when no resolution is under way. The objects
    /// carried by a delayed ability are kept until that same point.
    #[inline]
    pub fn forget_last_known(&mut self) {
        if !self.last_known.is_empty() {
            self.forget_unnamed_rows();
        }
        if !self.departed_spells.is_empty() {
            self.forget_departed_spells();
        }
        if !self.carried_objects.is_empty() {
            self.forget_unnamed_carried_objects();
        }
    }

    #[cold]
    #[inline(never)]
    fn forget_departed_spells(&mut self) {
        let mut kept: L::Queue<DepartedSpell<L>, DEPARTED_SPELLS> = Default::default();
        for row in self.departed_spells.iter() {
            let spell = row.entry.spell();
            if self
                .triggers
                .iter()
                .any(|tr| tr.of.source == spell || tr.info.object == spell)
                || self.stack.iter().any(|e| {
                    e.source() == spell || e.info().is_some_and(|info| info.object == spell)
                })
            {
                // A subset of a queue of the same capacity.
                kept.push_bounded(row.clone());
            }
        }
        self.departed_spells = kept;
    }

    #[cold]
    #[inline(never)]
    fn forget_unnamed_rows(&mut self) {
        let named = |r: ObjectRef<L>| {
            let names = |source, object| source == Some(r) || object == Some(r);
            self.triggers
                .iter()
                .any(|tr| names(tr.of.source, tr.info.object))
                || self
                    .delayed
                    .iter()
                    .any(|tr| names(tr.of.source, tr.info.object))
                || self.stack.iter().any(|entry| {
                    entry.source() == Some(r)
                        || entry.info().is_some_and(|i| i.object == Some(r))
                        || entry.paid() == Some(r)
                })
        };
        let mut kept: L::Queue<LastKnown<L>, LAST_KNOWN> = Default::default();
        for row in self.last_known.iter().filter(|row| named(row.object)) {
            // A subset of a queue of the same capacity.
            kept.push_bounded(*row);
        }
        self.last_known = kept;
    }

    /// A phased-in object uses its current characteristics. If it phases out again, a new
    /// snapshot must reflect what it was at the second phase-out.
    pub(crate) fn forget_phased_in_sources(&mut self, slots: Bitboard<L::Slot>) {
        if self.last_known.is_empty() {
            return;
        }
        let mut kept: L::Queue<LastKnown<L>, LAST_KNOWN> = Default::default();
        for row in self.last_known.iter() {
            if !(slots.contains(row.object.slot) && self.is_current(row.object)) {
                // A subset of a queue of the same capacity.
                kept.push_bounded(*row);
            }
        }
        self.last_known = kept;
    }

    /// Each row describes a different object that left its zone or is phased out.
    pub(crate) fn check_last_known(&self) -> Result<(), Violation> {
        let rows = self.last_known.as_slice();
        for (i, row) in rows.iter().enumerate() {
            check(
                !self.is_current(row.object) || self.object(row.object.slot).is_phased_out(),
                "last-known information of a current object that is phased in",
                None,
            )?;
            check(
                rows[..i].iter().all(|other| other.object != row.object),
                "two rows of last-known information of one object",
                None,
            )?;
        }
        let spells = self.departed_spells.as_slice();
        for (i, row) in spells.iter().enumerate() {
            let spell = row.entry.spell();
            check(spell.is_some(), "a kept spell's entry is a spell's", None)?;
            check(
                spells[..i].iter().all(|other| other.entry.spell() != spell),
                "two kept entries of one spell",
                None,
            )?;
        }
        Ok(())
    }
}
