//! What a stack entry is: a spell, or an ability with the object that has it.
//!
//! Implements: none. Stores the item of a stack entry.

use vellum_card::{Castings, FaceAbility, FaceIx};

use super::{AbilityController, TriggerInfo, TriggeredAbility};
use crate::ids::Seat;
use crate::layout::{Layout, Small};
use crate::object::ObjectRef;

/// An ability of a card, as it exists on the stack or waiting to go on it.
///
/// `A` says which abilities it can be: a [`FaceAbility`] for an activated ability, which may
/// be one another object grants, or a [`TriggeredAbility`] for a triggered ability, one of the
/// face's own, one a copy exception gives ([`vellum_card::CopyChange::Has`]), or one a casting
/// option creates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AbilityRef<L: Layout = Small, A = FaceAbility> {
    /// The object with the ability; an emblem's ability has none.
    pub source: Option<ObjectRef<L>>,
    /// The game index and face of the card that has the ability, which outlast the source
    /// (see [CR 113.7a]): "Once activated or triggered, an ability exists on the stack
    /// independently of its source."
    ///
    /// [CR 113.7a]: https://yawgatog.com/resources/magic-rules/#R1137a
    pub card: L::Card,
    pub face: FaceIx,
    pub ability: A,
    /// The player who activated the ability, or who controlled its source when it triggered
    /// (see [CR 603.3a]).
    ///
    /// [CR 603.3a]: https://yawgatog.com/resources/magic-rules/#R6033a
    pub controller: AbilityController<L>,
}

/// What a [`super::StackEntry`] is: a spell, an activated ability or a triggered ability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackItem<L: Layout = Small> {
    /// A spell: its card, in the stack zone, who controls it, the characteristics cast and their
    /// casting options paid.
    Spell {
        object: ObjectRef<L>,
        controller: Seat,
        card: L::Card,
        face: FaceIx,
        costs: Castings,
    },
    /// An activated ability (see CR 602.2a), and the one object its cost chose, where its
    /// effect reads what the cost took ([`vellum_card::Objects::Paid`]): the creature
    /// sacrificed or tapped to pay it (see [CR 608.2k]): "If an ability's effect refers to a
    /// specific untargeted object that has been previously referred to by that ability's cost
    /// or trigger condition, it still affects that object even if the object has changed
    /// characteristics." `None` for every other ability.
    ///
    /// [CR 608.2k]: https://yawgatog.com/resources/magic-rules/#R6082k
    Activated {
        of: AbilityRef<L>,
        paid: Option<ObjectRef<L>>,
    },
    /// A triggered ability, and what it triggered on (see CR 603.3).
    Triggered {
        of: AbilityRef<L, TriggeredAbility>,
        info: TriggerInfo<L>,
    },
}

/// The value a fixed queue's unused places hold. No rule reads it.
impl<L: Layout> Default for StackItem<L> {
    fn default() -> Self {
        StackItem::Activated {
            of: AbilityRef {
                source: None,
                card: L::Card::default(),
                face: FaceIx::default(),
                ability: FaceAbility::own(0),
                controller: Seat::default().into(),
            },
            paid: None,
        }
    }
}

// An activated ability's paid object fits beside its ability: the triggered variant, an ability
// and what it triggered on, is the largest.
const _: () = assert!(size_of::<StackItem<Small>>() == 16);

/// As a derived `Hash` would, but an activated ability's paid object only where it has one: a
/// game in which no cost is read by its effect hashes as it did before entries had one
/// (`vellum_bench` pins the hashes of its corpus).
impl<L: Layout> std::hash::Hash for StackItem<L> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        std::mem::discriminant(self).hash(h);
        match self {
            StackItem::Spell {
                object,
                controller,
                card,
                face,
                costs,
            } => {
                object.hash(h);
                controller.hash(h);
                card.hash(h);
                face.hash(h);
                costs.hash(h);
            }
            StackItem::Activated { of, paid } => {
                of.hash(h);
                if let Some(paid) = paid {
                    paid.hash(h);
                }
            }
            StackItem::Triggered { of, info } => {
                of.hash(h);
                info.hash(h);
            }
        }
    }
}
