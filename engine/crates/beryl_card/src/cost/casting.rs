//! The ways a spell may be cast besides paying its mana cost: alternative and additional
//! costs, and which of them a cast paid.

use crate::Ability;
use crate::cost::{Cost, CostPart};
use crate::definition::Face;
use crate::filter::Filter;
use crate::ids::Zone;
use crate::index::{AbilityIx, CastingIx};
use crate::mana::ManaCost;

/// An alternative or additional cost printed on a face, which its caster may choose to pay as
/// they cast it ([CR 601.2b](https://yawgatog.com/resources/magic-rules/#R6012b)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CastingOption {
    /// [CR 702.33a](https://yawgatog.com/resources/magic-rules/#R70233a): "'Kicker [cost]'
    /// means 'You may pay an additional [cost] as you cast this spell.'" `min_x` is the
    /// least X a kicker of {X} allows, 1 for "X can't be 0".
    Kicker { cost: ManaCost, min_x: u8 },
    /// [CR 702.175a](https://yawgatog.com/resources/magic-rules/#R702175a): "'Offspring
    /// [cost]' means 'You may pay an additional [cost] as you cast this spell'".
    Offspring(ManaCost),
    /// [CR 702.176a](https://yawgatog.com/resources/magic-rules/#R702176a): "'Impending
    /// N--[cost]' means 'You may choose to pay [cost] rather than pay this spell's mana
    /// cost,' 'If you chose to pay this permanent's impending cost, it enters with N time
    /// counters on it,'".
    Impending { cost: ManaCost, counters: u8 },
    /// [CR 702.96a](https://yawgatog.com/resources/magic-rules/#R70296a): "Overload [cost]"
    /// means "You may choose to pay [cost] rather than pay this spell's mana cost" and "If you
    /// chose to pay this spell's overload cost, change its text by replacing all instances of
    /// the word 'target' with the word 'each.'" The changed text is the face's spell ability
    /// at index `ability`, an untargeted [`AbilityKind::Spell`](crate::AbilityKind::Spell) the face lists after its own.
    Overload { cost: ManaCost, ability: AbilityIx },
    /// [CR 702.74a](https://yawgatog.com/resources/magic-rules/#R70274a): "Evoke [cost]" means
    /// "You may cast this card by paying [cost] rather than paying its mana cost" and "When
    /// this permanent enters, if its evoke cost was paid, its controller sacrifices it." The
    /// cost is `cost` and `parts`, as Subtlety's "Evoke--Exile a blue card from your hand."
    /// The face lists [`Ability::evoke`](crate::Ability::evoke) too.
    Evoke {
        cost: ManaCost,
        parts: &'static [CostPart],
    },
    /// An alternative cost no keyword names
    /// ([CR 118.9](https://yawgatog.com/resources/magic-rules/#R1189)): "Some spells have
    /// alternative costs. An alternative cost is a cost listed in a spell's text, or applied
    /// to it from another effect, that its controller may pay rather than paying the spell's
    /// mana cost." The cost is `cost` and `parts`, as Force of Will's "You may pay 1 life and
    /// exile a blue card from your hand rather than pay this spell's mana cost."
    Alternative {
        condition: Option<&'static crate::Condition>,
        cost: ManaCost,
        parts: &'static [CostPart],
    },
    /// Escape ([CR 702.138a]): "Escape represents a static ability that functions while the
    /// card with escape is in a player's graveyard. 'Escape [cost]' means 'You may cast this
    /// card from your graveyard by paying [cost] rather than paying its mana cost.'" A face
    /// lists its printed escape cost here, with [`crate::Ability::escape`] for the keyword
    /// ability. For escape granted by an effect, [`Castings::ESCAPE`] selects the face's
    /// mana cost and [`ESCAPE_EXILES`].
    ///
    /// [CR 702.138a]: https://yawgatog.com/resources/magic-rules/#R702138a
    Escape {
        cost: ManaCost,
        parts: &'static [CostPart],
    },
    /// Mutate ([CR 702.140a]): "'Mutate [cost]' means 'You may pay [cost] rather than pay this
    /// spell's mana cost. If you do, it becomes a mutating creature spell and targets a
    /// non-Human creature with the same owner as this spell.'" The mutating creature spell's target and what it does as it resolves are the
    /// face's spell ability at index `ability` ([`crate::Effect::Mutate`]), which the face
    /// lists after its own and which only a spell cast for its mutate cost has.
    ///
    /// [CR 702.140a]: https://yawgatog.com/resources/magic-rules/#R702140a
    Mutate { cost: ManaCost, ability: AbilityIx },
    /// Morph ([CR 702.37a]): "You may cast this card as a 2/2 face-down creature with
    /// no text, no name, no subtypes, and no mana cost by paying {3} rather than paying
    /// its mana cost." The listed cost turns the permanent face up (see CR 702.37e).
    ///
    /// [CR 702.37a]: https://yawgatog.com/resources/magic-rules/#R70237a
    Morph(Cost),
    /// Choose both halves of a split card when casting it from hand.
    Fuse,
    /// Prototype ([CR 702.160a]): "A player who casts a spell with prototype can choose to
    /// cast that card 'prototyped.' If they do, the alternative set of its power, toughness,
    /// and mana cost characteristics are used." The face lists it with that set, and the
    /// definition supplies the face it makes ([`crate::Face::prototyped`]) after the printed
    /// one, at [`crate::FaceIx::PROTOTYPE`]. A prototyped spell is cast as that face with
    /// this option chosen, so it is not an alternative cost (see [CR 719.3]) and adds none.
    ///
    /// [CR 702.160a]: https://yawgatog.com/resources/magic-rules/#R702160a
    /// [CR 719.3]: https://yawgatog.com/resources/magic-rules/#R7193
    Prototype {
        cost: ManaCost,
        power: i8,
        toughness: i8,
    },
    /// Dash ([CR 702.109a]): "You may cast this card by paying [cost] rather than its
    /// mana cost". The face lists [`crate::Ability::dash`] for the permanent's haste.
    ///
    /// [CR 702.109a]: https://yawgatog.com/resources/magic-rules/#R702109a
    Dash(ManaCost),
    /// Warp ([CR 702.185a]): "You may cast this card from your hand by paying [cost]
    /// rather than its mana cost". The paid option supplies the delayed ability.
    ///
    /// [CR 702.185a]: https://yawgatog.com/resources/magic-rules/#R702185a
    Warp(ManaCost),
    /// Miracle ([CR 702.94a]): "'Miracle [cost]' means 'You may reveal this card from your
    /// hand as you draw it if it's the first card you've drawn this turn. When you reveal this
    /// card this way, you may cast it by paying [cost] rather than its mana cost.'" Priority
    /// never offers it: only the linked trigger's cast does. The face lists
    /// [`crate::Ability::miracle`] for that trigger.
    ///
    /// [CR 702.94a]: https://yawgatog.com/resources/magic-rules/#R70294a
    Miracle(ManaCost),
    /// Flashback printed on a face ([CR 702.34a]): "'Flashback [cost]' means 'You may cast
    /// this card from your graveyard if the resulting spell is an instant or sorcery spell by
    /// paying [cost] rather than paying its mana cost' and 'If the flashback cost was paid,
    /// exile this card instead of putting it anywhere else any time it would leave the
    /// stack.'" The cost is `cost` and `parts`, as Dread Return's "Flashback--Sacrifice three
    /// creatures" or Faithless Looting's "Flashback {2}{R}". Flashback an effect grants
    /// for the card's mana cost is a casting permission instead
    /// ([`crate::Effect::GainFlashback`]).
    ///
    /// [CR 702.34a]: https://yawgatog.com/resources/magic-rules/#R70234a
    Flashback {
        cost: ManaCost,
        parts: &'static [CostPart],
    },
    /// Replicate ([CR 702.56a]): "'Replicate [cost]' means 'As an additional cost to cast
    /// this spell, you may pay [cost] any number of times' and 'When you cast this spell, if
    /// a replicate cost was paid for it, copy it for each time its replicate cost was paid. If
    /// the spell has any targets, you may choose new targets for any of the copies.'" The face
    /// lists [`crate::Ability::replicate`] for the cast trigger.
    ///
    /// [CR 702.56a]: https://yawgatog.com/resources/magic-rules/#R70256a
    Replicate(ManaCost),
}

/// The part of a granted escape cost that is not mana ([`CastingOption::Escape`]): "exile
/// three other cards from your graveyard". The one card that grants escape says three, so the
/// number is fixed here rather than carried by every cast.
pub static ESCAPE_EXILES: [CostPart; 1] = [CostPart::exile_other(3, Zone::Graveyard, Filter::Any)];

/// Which keyword a [`CastingOption`] is, as an effect asks whether its cost was paid
/// ([`crate::Condition::Paid`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CastingKind {
    Kicker,
    /// The second kicker cost of a face with two distinct kicker costs
    /// ("Kicker [cost1] and/or [cost2]", [CR 702.33a](https://yawgatog.com/resources/magic-rules/#R70233a)).
    SecondKicker,
    Offspring,
    Impending,
    Overload,
    Evoke,
    Alternative,
    /// Escape, as "it escaped" asks ([CR 702.138b]): "A spell or permanent 'escaped' if that
    /// spell or the spell that became that permanent as it resolved was cast from a graveyard
    /// with an escape ability."
    ///
    /// [CR 702.138b]: https://yawgatog.com/resources/magic-rules/#R702138b
    Escape,
    Mutate,
    Dash,
    Warp,
    Miracle,
    /// A printed flashback cost ([`CastingOption::Flashback`]).
    Flashback,
    Replicate,
}

impl CastingKind {
    /// This kind's position in the list of remembered casting costs.
    pub(crate) const fn index(self) -> u8 {
        self as u8
    }
}

/// The kinds of cost paid for one spell, as its cast triggers and the permanent it becomes
/// remember them.
/// The low three bits and the top bit record the additional kinds, the top bit being
/// replicate. The four bits between them encode which one alternative
/// was paid, if any (see CR 118.9a): "Only one alternative cost can be applied to any one
/// spell as it's being cast."
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CastingKinds(u8);

const _: () = assert!(size_of::<CastingKinds>() == 1);
// Every alternative's code must fit in the four bits below the replicate bit.
const _: () = assert!(CastingKind::Flashback.index() - CastingKinds::ALTERNATIVE_OFFSET < 16);

impl CastingKinds {
    pub const NONE: CastingKinds = CastingKinds(0);

    const REPLICATE: u8 = 1 << 7;
    const ADDITIONAL_MASK: u8 = Self::REPLICATE | 0b111;
    const ALTERNATIVE_SHIFT: u8 = 3;
    const ALTERNATIVE_OFFSET: u8 = Self::ALTERNATIVE_SHIFT - 1;

    /// Records an additional cost or the single alternative cost.
    #[inline]
    #[must_use]
    pub const fn with(self, kind: CastingKind) -> CastingKinds {
        let index = kind.index();
        if matches!(kind, CastingKind::Replicate) {
            CastingKinds(self.0 | Self::REPLICATE)
        } else if index < Self::ALTERNATIVE_SHIFT {
            CastingKinds(self.0 | (1 << index))
        } else {
            let code = index - Self::ALTERNATIVE_OFFSET;
            let alternative = code << Self::ALTERNATIVE_SHIFT;
            debug_assert!(self.alternative() == 0 || self.alternative() == code);
            CastingKinds((self.0 & Self::ADDITIONAL_MASK) | alternative)
        }
    }

    #[inline]
    pub const fn contains(self, kind: CastingKind) -> bool {
        let index = kind.index();
        if matches!(kind, CastingKind::Replicate) {
            self.0 & Self::REPLICATE != 0
        } else if index < Self::ALTERNATIVE_SHIFT {
            self.0 & (1 << index) != 0
        } else {
            self.alternative() == index - Self::ALTERNATIVE_OFFSET
        }
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The kinds other than replicate, for a cast trigger that records it separately.
    #[must_use]
    pub const fn without_replicate(self) -> CastingKinds {
        CastingKinds(self.0 & !Self::REPLICATE)
    }

    /// The compact value used to store these kinds with a cast trigger.
    pub const fn packed(self) -> u8 {
        self.0
    }

    /// Restores a value produced by [`CastingKinds::packed`].
    pub const fn from_packed(packed: u8) -> CastingKinds {
        let kinds = CastingKinds(packed);
        assert!((kinds.alternative() as u32) + (Self::ALTERNATIVE_OFFSET as u32) < u16::BITS);
        kinds
    }

    const fn alternative(self) -> u8 {
        (self.0 & !Self::ADDITIONAL_MASK) >> Self::ALTERNATIVE_SHIFT
    }

    /// A bit for each kind in the order of the list, as a memo store indexes it.
    #[inline]
    pub const fn bits(self) -> u16 {
        let additional = (self.0 & 0b111) as u16
            | (((self.0 & Self::REPLICATE) as u16) << (CastingKind::Replicate.index() - 7));
        let alternative = self.alternative();
        if alternative == 0 {
            additional
        } else {
            additional | (1 << (alternative + Self::ALTERNATIVE_OFFSET))
        }
    }
}

impl CastingOption {
    /// An unconditional alternative to the spell's mana cost.
    pub const fn alternative(cost: ManaCost, parts: &'static [CostPart]) -> Self {
        Self::Alternative {
            condition: None,
            cost,
            parts,
        }
    }

    /// An alternative cost available when the condition holds for the caster.
    pub const fn alternative_if(
        condition: &'static crate::Condition,
        cost: ManaCost,
        parts: &'static [CostPart],
    ) -> Self {
        Self::Alternative {
            condition: Some(condition),
            cost,
            parts,
        }
    }

    /// The delayed ability the paid option creates when its spell becomes a permanent
    /// (see [CR 608.3g]). The ability receives the new permanent as
    /// [`crate::Objects::TriggeredOn`].
    ///
    /// [CR 608.3g]: https://yawgatog.com/resources/magic-rules/#R6083g
    pub const fn resolution_trigger(self) -> Option<&'static Ability> {
        match self {
            CastingOption::Dash(_) => Some(&Ability::DASH_RETURN),
            CastingOption::Warp(_) => Some(const { &Ability::warp() }),
            CastingOption::Kicker { .. }
            | CastingOption::Offspring(_)
            | CastingOption::Replicate(_)
            | CastingOption::Impending { .. }
            | CastingOption::Overload { .. }
            | CastingOption::Evoke { .. }
            | CastingOption::Alternative { .. }
            | CastingOption::Escape { .. }
            | CastingOption::Mutate { .. }
            | CastingOption::Morph(_)
            | CastingOption::Fuse
            | CastingOption::Prototype { .. }
            | CastingOption::Miracle(_)
            | CastingOption::Flashback { .. } => None,
        }
    }

    /// "Overload [cost]", whose changed text is the face's ability at `ability`, counting
    /// from 0: [`CastingOption::Overload`], as a card file writes it.
    pub const fn overload(cost: ManaCost, ability: u8) -> CastingOption {
        CastingOption::Overload {
            cost,
            ability: AbilityIx::new(ability),
        }
    }

    /// "Mutate [cost]", whose mutating creature spell's ability is the face's ability at
    /// `ability`, counting from 0: [`CastingOption::Mutate`], as a card file writes it.
    pub const fn mutate(cost: ManaCost, ability: u8) -> CastingOption {
        CastingOption::Mutate {
            cost,
            ability: AbilityIx::new(ability),
        }
    }

    /// The face's ability that only a spell cast with this option paid has: an overloaded
    /// spell's changed text, or a mutating creature spell's target and merge.
    pub const fn ability(self) -> Option<AbilityIx> {
        match self {
            CastingOption::Overload { ability, .. } | CastingOption::Mutate { ability, .. } => {
                Some(ability)
            }
            CastingOption::Kicker { .. }
            | CastingOption::Offspring(_)
            | CastingOption::Replicate(_)
            | CastingOption::Impending { .. }
            | CastingOption::Evoke { .. }
            | CastingOption::Dash(_)
            | CastingOption::Warp(_)
            | CastingOption::Alternative { .. }
            | CastingOption::Escape { .. }
            | CastingOption::Morph(_)
            | CastingOption::Fuse
            | CastingOption::Prototype { .. }
            | CastingOption::Miracle(_)
            | CastingOption::Flashback { .. } => None,
        }
    }

    /// The kind of cost paid by choosing this option. Morph, fuse and prototype select a
    /// different set of spell characteristics, which supply the base cost.
    pub const fn kind(self) -> Option<CastingKind> {
        Some(match self {
            CastingOption::Kicker { .. } => CastingKind::Kicker,
            CastingOption::Offspring(_) => CastingKind::Offspring,
            CastingOption::Replicate(_) => CastingKind::Replicate,
            CastingOption::Impending { .. } => CastingKind::Impending,
            CastingOption::Overload { .. } => CastingKind::Overload,
            CastingOption::Evoke { .. } => CastingKind::Evoke,
            CastingOption::Dash(_) => CastingKind::Dash,
            CastingOption::Warp(_) => CastingKind::Warp,
            CastingOption::Alternative { .. } => CastingKind::Alternative,
            CastingOption::Escape { .. } => CastingKind::Escape,
            CastingOption::Mutate { .. } => CastingKind::Mutate,
            CastingOption::Miracle(_) => CastingKind::Miracle,
            CastingOption::Flashback { .. } => CastingKind::Flashback,
            CastingOption::Morph(_) | CastingOption::Fuse | CastingOption::Prototype { .. } => {
                return None;
            }
        })
    }

    /// Whether it is paid rather than the mana cost
    /// ([CR 118.9](https://yawgatog.com/resources/magic-rules/#R1189)) instead of on top of
    /// it.
    pub fn is_alternative(self) -> bool {
        matches!(
            self,
            CastingOption::Impending { .. }
                | CastingOption::Overload { .. }
                | CastingOption::Evoke { .. }
                | CastingOption::Dash(_)
                | CastingOption::Warp(_)
                | CastingOption::Alternative { .. }
                | CastingOption::Escape { .. }
                | CastingOption::Mutate { .. }
                | CastingOption::Morph(_)
                | CastingOption::Miracle(_)
                | CastingOption::Flashback { .. }
        )
    }

    /// Whether it is a cost printed on a face for casting the card from a graveyard: escape
    /// (see CR 702.138a) or flashback (see CR 702.34a). Only a card in its caster's graveyard
    /// may be cast for one, and only for one.
    pub const fn from_graveyard(self) -> bool {
        matches!(
            self,
            CastingOption::Escape { .. } | CastingOption::Flashback { .. }
        )
    }

    /// Its mana cost: all of it, or the mana part of an evoke or alternative cost.
    pub fn cost(self) -> ManaCost {
        match self {
            CastingOption::Kicker { cost, .. }
            | CastingOption::Offspring(cost)
            | CastingOption::Replicate(cost)
            | CastingOption::Impending { cost, .. }
            | CastingOption::Overload { cost, .. }
            | CastingOption::Evoke { cost, .. }
            | CastingOption::Dash(cost)
            | CastingOption::Warp(cost)
            | CastingOption::Alternative { cost, .. }
            | CastingOption::Escape { cost, .. }
            | CastingOption::Mutate { cost, .. }
            | CastingOption::Flashback { cost, .. }
            | CastingOption::Miracle(cost) => cost,
            CastingOption::Morph(_) => ManaCost::generic(3),
            // The prototyped face's own mana cost is the spell's: nothing is added to it.
            CastingOption::Fuse | CastingOption::Prototype { .. } => ManaCost::NONE,
        }
    }

    /// The parts of its cost that are not mana.
    pub fn parts(self) -> &'static [CostPart] {
        match self {
            CastingOption::Evoke { parts, .. }
            | CastingOption::Alternative { parts, .. }
            | CastingOption::Escape { parts, .. }
            | CastingOption::Flashback { parts, .. } => parts,
            CastingOption::Kicker { .. }
            | CastingOption::Offspring(_)
            | CastingOption::Replicate(_)
            | CastingOption::Impending { .. }
            | CastingOption::Overload { .. }
            | CastingOption::Dash(_)
            | CastingOption::Warp(_)
            | CastingOption::Mutate { .. }
            | CastingOption::Morph(_)
            | CastingOption::Fuse
            | CastingOption::Prototype { .. }
            | CastingOption::Miracle(_) => &[],
        }
    }

    /// "Prototype [cost] -- [power]/[toughness]" ([`CastingOption::Prototype`]), as the card
    /// store's generated face writes it.
    pub const fn prototype(cost: ManaCost, power: i8, toughness: i8) -> CastingOption {
        CastingOption::Prototype {
            cost,
            power,
            toughness,
        }
    }
}

/// A set of a face's casting options ([`Face::casting`]): those chosen for one cast, as its
/// decision option and stack entry record them. A bit for each option the face lists, at
/// most [`Castings::MOST`], [`Castings::FREE`] for a cast without paying its mana cost that a
/// rule change gives, and [`Castings::ESCAPE`] for a cast with the escape an effect grants
/// the card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Castings(u8);

// The face's options, the free cast and the granted escape each have their own bits.
const _: () = assert!(
    Castings::FREE.0 == 1 << Castings::MOST
        && Castings::ESCAPE.0 == 1 << (Castings::MOST + 1)
        && Castings::MOST + 2 == u8::BITS as usize
);

impl Castings {
    pub const NONE: Castings = Castings(0);
    /// The fuse option of the combined spell characteristics.
    pub const FUSE: Castings = Castings::only(0);

    /// The most options a face lists: the last two bits are [`Castings::FREE`] and
    /// [`Castings::ESCAPE`].
    pub const MOST: usize = 6;

    /// Cast without paying its mana cost, the alternative cost a rule change in force gives
    /// ([`crate::Governed::AlternativeCost`]), as Omniscience's "You may cast spells from your
    /// hand without paying their mana costs." It lists no option of the face, and no
    /// alternative cost of the face is paid with it (see CR 118.9a).
    pub const FREE: Castings = Castings(1 << Castings::MOST);

    /// Cast with the escape an effect grants the card ([`CastingOption::Escape`]), its cost
    /// the card's mana cost and [`ESCAPE_EXILES`].
    pub const ESCAPE: Castings = Castings(1 << (Castings::MOST + 1));

    /// The option at index `i` in [`Face::casting`] alone, counting from 0, as a scenario
    /// writes it.
    pub const fn only(i: u8) -> Castings {
        assert!((i as usize) < Castings::MOST, "six options at most");
        Castings(1 << i)
    }

    /// The same options, with the option at index `i` in [`Face::casting`] too, counting from 0.
    #[must_use]
    pub const fn with(self, i: u8) -> Castings {
        assert!((i as usize) < Castings::MOST, "six options at most");
        Castings(self.0 | (1 << i))
    }

    /// Every set of `face`'s options, the empty one first.
    pub fn subsets(face: &Face) -> impl Iterator<Item = Castings> {
        let n = face.casting.len();
        debug_assert!(n <= Castings::MOST);
        (0..(1u16 << n)).map(|m| Castings(u8::try_from(m).expect("six options at most")))
    }

    /// The same options, with the granted escape too.
    #[must_use]
    pub const fn with_escape(self) -> Castings {
        Castings(self.0 | Castings::ESCAPE.0)
    }

    /// The same options, cast without paying the mana cost under a rule ([`Castings::FREE`]).
    #[must_use]
    pub const fn with_free(self) -> Castings {
        Castings(self.0 | Castings::FREE.0)
    }

    /// Whether it is a cast without paying the mana cost under a rule ([`Castings::FREE`]).
    pub const fn is_free(self) -> bool {
        self.0 & Castings::FREE.0 != 0
    }

    /// Whether it is a cast with the escape an effect grants ([`Castings::ESCAPE`]).
    pub const fn escapes(self) -> bool {
        self.0 & Castings::ESCAPE.0 != 0
    }

    /// Whether it pays either a printed or a granted escape cost.
    pub fn pays_escape(self, face: &Face) -> bool {
        self.escapes()
            || (!self.is_empty()
                && self
                    .paid(face)
                    .any(|option| matches!(option, CastingOption::Escape { .. })))
    }

    /// Whether it pays a flashback cost printed on `face` ([`CastingOption::Flashback`]).
    pub fn pays_printed_flashback(self, face: &Face) -> bool {
        !self.is_empty()
            && self
                .paid(face)
                .any(|option| matches!(option, CastingOption::Flashback { .. }))
    }

    /// Whether it has the option at `option` in [`Face::casting`].
    pub fn contains(self, option: CastingIx) -> bool {
        usize::from(option.get()) < Castings::MOST && self.0 & (1 << option.get()) != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The set as a bitmask over [`Face::casting`], the form scenario files are exported in.
    pub fn bits(self) -> u8 {
        self.0
    }

    /// The indices in [`Face::casting`] of its options, in order: not the granted escape or
    /// the free cast, which the face doesn't list.
    pub fn indices(self) -> impl Iterator<Item = CastingIx> {
        (0..u8::try_from(Castings::MOST).expect("the option count fits in a byte"))
            .filter(move |&i| self.0 & (1 << i) != 0)
            .map(CastingIx::new)
    }

    /// The options of `face` it has, in the face's order, and then the granted escape, its
    /// cost the face's mana cost ([`CastingOption::Escape`]).
    pub fn paid(self, face: &Face) -> impl Iterator<Item = CastingOption> + '_ {
        let escape = self.escapes().then_some(CastingOption::Escape {
            cost: face.cost,
            parts: &ESCAPE_EXILES,
        });
        face.casting
            .iter()
            .enumerate()
            .filter(move |&(i, _)| i < Castings::MOST && self.0 & (1 << i) != 0)
            .map(|(_, &o)| o)
            .chain(escape)
    }

    /// The kinds of cost paid for `face`, mapping the first [`CastingOption::Kicker`] to
    /// [`CastingKind::Kicker`], the second to [`CastingKind::SecondKicker`], and every other
    /// option via [`CastingOption::kind`].
    pub fn kinds(self, face: &Face) -> CastingKinds {
        let mut kinds = CastingKinds::NONE;
        let mut kickers = 0u8;
        for (i, &option) in face.casting.iter().enumerate() {
            let is_kicker = matches!(option, CastingOption::Kicker { .. });
            if i < Castings::MOST && self.0 & (1 << i) != 0 {
                let kind = if is_kicker {
                    Some(if kickers == 0 {
                        CastingKind::Kicker
                    } else {
                        CastingKind::SecondKicker
                    })
                } else {
                    option.kind()
                };
                if let Some(kind) = kind {
                    kinds = kinds.with(kind);
                }
            }
            if is_kicker {
                kickers += 1;
            }
        }
        if self.escapes() {
            kinds = kinds.with(CastingKind::Escape);
        }
        kinds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mana;

    #[test]
    fn casting_kinds_packs_all_additional_and_alternative_kinds_in_one_byte() {
        assert_eq!(size_of::<CastingKinds>(), 1);
        let alternatives = [
            CastingKind::Impending,
            CastingKind::Overload,
            CastingKind::Evoke,
            CastingKind::Alternative,
            CastingKind::Escape,
            CastingKind::Mutate,
            CastingKind::Dash,
            CastingKind::Warp,
            CastingKind::Miracle,
            CastingKind::Flashback,
        ];
        for &alt in &alternatives {
            let kinds = CastingKinds::NONE
                .with(CastingKind::Kicker)
                .with(CastingKind::SecondKicker)
                .with(CastingKind::Offspring)
                .with(alt);
            let roundtrip = CastingKinds::from_packed(kinds.packed());
            assert_eq!(roundtrip, kinds);
            assert!(roundtrip.contains(CastingKind::Kicker));
            assert!(roundtrip.contains(CastingKind::SecondKicker));
            assert!(roundtrip.contains(CastingKind::Offspring));
            assert!(roundtrip.contains(alt));
            for &other in &alternatives {
                assert_eq!(roundtrip.contains(other), other == alt);
            }
            let bits = roundtrip.bits();
            assert_eq!(bits & 0b111, 0b111);
            assert_eq!(bits & (1 << alt.index()), 1 << alt.index());
            assert_eq!(bits.count_ones(), 4);
        }
    }

    #[test]
    fn castings_kinds_distinguishes_first_and_second_kicker() {
        static DUAL: Face = Face::EMPTY.casting(&[
            CastingOption::Kicker {
                cost: mana("{G}"),
                min_x: 0,
            },
            CastingOption::Kicker {
                cost: mana("{1}{U}"),
                min_x: 0,
            },
        ]);
        assert_eq!(Castings::NONE.kinds(&DUAL), CastingKinds::NONE);
        assert_eq!(
            Castings::only(0).kinds(&DUAL),
            CastingKinds::NONE.with(CastingKind::Kicker)
        );
        assert_eq!(
            Castings::only(1).kinds(&DUAL),
            CastingKinds::NONE.with(CastingKind::SecondKicker)
        );
        assert_eq!(
            Castings::only(0).with(1).kinds(&DUAL),
            CastingKinds::NONE
                .with(CastingKind::Kicker)
                .with(CastingKind::SecondKicker)
        );
    }
}
