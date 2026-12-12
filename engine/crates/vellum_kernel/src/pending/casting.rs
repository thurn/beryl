//! A spell being cast or an ability being activated: what it puts on the stack, and the
//! choices made so far.
//!
//! Implements: none. Stores the progress of a casting while it waits for a decision.

use vellum_card::{SpecIx, Zone};

use super::CastStep;
use crate::ids::Seat;
use crate::layout::{Layout, Number, Small};

/// What a [`Casting`] puts on the stack, which decides the steps it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CastKind {
    /// A spell being cast. `free`: cast without paying its mana cost (see [CR 118.9]).
    /// `resolving`: cast during the resolution of another spell or ability, so no player
    /// receives priority after it is cast (see [CR 608.2g]).
    ///
    /// [CR 118.9]: https://yawgatog.com/resources/magic-rules/#R1189
    /// [CR 608.2g]: https://yawgatog.com/resources/magic-rules/#R6082g
    Spell { free: bool, resolving: bool },
    /// An activated ability being activated (see CR 602.2).
    Activation,
    /// A triggered ability being put on the stack: targets only, no costs and no change of
    /// priority (see CR 603.3d).
    Trigger,
}

/// A spell being cast or an ability being activated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Casting<L: Layout = Small> {
    pub player: Seat,
    pub kind: CastKind,
    pub step: CastStep<L>,
    /// The target spec being chosen (see CR 601.2c).
    pub spec: SpecIx,
    /// Generic mana of the cost that a part paid with objects rather than with mana
    /// ([`vellum_card::Measure::ForGeneric`]). The steps after that part read it.
    pub substituted: u8,
    /// The colored symbols of the cost that creatures paid for convoke rather than mana
    /// ([`vellum_card::Measure::ForMana`]), three bits a color in W, U, B, R, G order: the
    /// count of color `c` is `(paid_colors >> (3 * c)) & 7`. Generic mana they paid is in
    /// `substituted`. The steps after that part read it ([`Casting::paid`]).
    pub paid_colors: u16,
    /// Which hybrid symbols were paid by tapping creatures for convoke (see CR 702.51a).
    pub paid_hybrid: vellum_card::Hybrid,
    /// Where a spell was before it moved to the stack (see CR 601.2a).
    pub from: Zone,
    /// Whether the spell uses [`vellum_card::Ability::cast_from_graveyard_each_turn`]
    /// ([`Casting::from_graveyard_permission`]) in bit 7, and in bits 0 to 6
    /// [`Casting::cost_choice`]: one byte, as `Pending::Casting` has no room for two. Read and
    /// write it through those methods; it is public so that a casting can be copied with
    /// another field changed.
    pub packed: u8,
    /// How many of the cost's Phyrexian symbols are paid with 2 life each, as
    /// [`CastStep::Phyrexian`] chose (see CR 107.4f). The cost's other Phyrexian symbols
    /// are paid with mana.
    pub phyrexian_life: u8,
    /// Times a repeatable additional cost is paid: replicate or multikicker, as
    /// [`CastStep::Replicate`] chose (see CR 702.56a and see CR 702.33c).
    pub replicates: L::Count,
    /// The generic mana reduction determined before any activation costs are paid, and a
    /// spell's emerge reduction (see CR 702.119a).
    pub activation_reduction: L::Mana,
}

// `Pending::Casting` is held in the state: a field added to a casting fits in its padding.
const _: () = assert!(size_of::<Casting<Small>>() == 64);

// Preserve the state hash for ordinary casts and activations in saved rollout corpora.
impl<L: Layout> std::hash::Hash for Casting<L> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        (
            self.player,
            self.kind,
            self.step,
            self.spec,
            self.substituted,
        )
            .hash(h);
        if !matches!(self.from, Zone::Nowhere | Zone::Hand) {
            self.from.hash(h);
        }
        if self.from_graveyard_permission() {
            true.hash(h);
        }
        if self.paid_colors != 0 {
            self.paid_colors.hash(h);
        }
        if !self.paid_hybrid.is_empty() {
            self.paid_hybrid.hash(h);
        }
        if !self.activation_reduction.is_zero() {
            self.activation_reduction.hash(h);
        }
        if self.phyrexian_life != 0 {
            self.phyrexian_life.hash(h);
        }
        if !self.replicates.is_zero() {
            self.replicates.hash(h);
        }
        if self.cost_choice().is_some() {
            self.cost_choice().hash(h);
        }
    }
}

impl<L: Layout> Casting<L> {
    /// A casting of `kind` by `player` that starts at `step`, at the first target spec.
    pub fn new(player: Seat, kind: CastKind, step: CastStep<L>) -> Casting<L> {
        Casting {
            player,
            kind,
            step,
            spec: SpecIx::default(),
            substituted: 0,
            paid_colors: 0,
            paid_hybrid: vellum_card::Hybrid::NONE,
            from: Zone::Nowhere,
            packed: 0,
            phyrexian_life: 0,
            replicates: L::Count::ZERO,
            activation_reduction: L::Mana::ZERO,
        }
    }

    const GRAVEYARD_PERMISSION: u8 = 1 << 7;

    /// The spell uses [`vellum_card::Ability::cast_from_graveyard_each_turn`]. The permission
    /// limits the value of X and is used as the spell becomes cast.
    #[inline]
    pub fn from_graveyard_permission(&self) -> bool {
        self.packed & Self::GRAVEYARD_PERMISSION != 0
    }

    /// The same casting, using the permission or not.
    #[must_use]
    pub fn with_graveyard_permission(mut self, uses: bool) -> Casting<L> {
        self.packed = (self.packed & !Self::GRAVEYARD_PERMISSION)
            | if uses { Self::GRAVEYARD_PERMISSION } else { 0 };
        self
    }

    /// The index of the alternative of the cost's choice of costs
    /// ([`vellum_card::CostPart::OneOf`]) that is paid, as [`CastStep::CostChoice`] chose
    /// (see CR 601.2b and see CR 601.2f), or `None` before the choice and for a cost with none.
    #[inline]
    pub fn cost_choice(&self) -> Option<u8> {
        (self.packed & !Self::GRAVEYARD_PERMISSION).checked_sub(1)
    }

    /// Records that the alternative at `index`, below 127, is paid.
    pub fn choose_cost(&mut self, index: u8) {
        debug_assert!(
            index < 127,
            "a choice of costs has fewer than 127 alternatives"
        );
        self.packed = (self.packed & Self::GRAVEYARD_PERMISSION) | (index + 1);
    }

    /// How many symbols of the color with [`vellum_card::ManaColor`] index `color` (0 to 4)
    /// creatures paid for convoke ([`Casting::paid_colors`]).
    pub fn paid(&self, color: usize) -> u8 {
        u8::try_from((self.paid_colors >> (3 * color)) & 7).expect("three bits")
    }

    /// Records that a creature paid one symbol of the color with index `color` (0 to 4). An
    /// eighth symbol of one color does not fit its three bits: no cost the card table holds
    /// has more than seven colored symbols of one color, so that is `Full`, and the game goes
    /// on in a larger layout, which keeps the same field.
    pub fn pay_color(&mut self, color: usize) -> Result<(), crate::fixed::Full> {
        if self.paid(color) == 7 {
            return Err(crate::fixed::Full::here());
        }
        self.paid_colors += 1 << (3 * color);
        Ok(())
    }

    /// Whether this is a spell cast without paying its mana cost (see CR 118.9).
    pub fn free(&self) -> bool {
        matches!(self.kind, CastKind::Spell { free: true, .. })
    }

    /// Whether this is a spell cast during another's resolution (see CR 608.2g).
    pub fn resolving(&self) -> bool {
        matches!(
            self.kind,
            CastKind::Spell {
                resolving: true,
                ..
            }
        )
    }

    /// Whether this puts a triggered ability on the stack (see CR 603.3d).
    pub fn triggered(&self) -> bool {
        self.kind == CastKind::Trigger
    }
}
