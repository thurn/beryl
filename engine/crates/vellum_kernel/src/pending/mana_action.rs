//! Records the action being replayed while a mana replacement waits for the player's choice.
//!
//! Implements: none. Stores an action's original question and the answers given during it.

use vellum_card::{Cost, ManaCost, ObjectAbility};

use crate::decision::Opt;
use crate::ids::Seat;
use crate::layout::{Layout, Small};
use crate::object::ObjectRef;
use crate::pending::{Casting, FaceUpPayment, Pending};

/// The pending action before entering an explicit mana activation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ManaActionStart<L: Layout> {
    Priority(Seat, Opt<L>),
    Casting(Casting<L>),
    ChangingColor(L::Slot, ObjectAbility),
    Outlet(L::Slot, ObjectAbility, Option<L::Slot>),
    Price(L::Slot, ObjectAbility, ManaCost),
    FacingUp(L::Slot, Cost, FaceUpPayment<L>),
    Companion(Seat, ManaCost),
    Attacking(ManaCost<L::Mana>),
}

impl Copy for ManaActionStart<Small> {}

impl<L: Layout> ManaActionStart<L> {
    pub fn of(pending: &Pending<L>) -> Option<Self> {
        Some(match pending {
            Pending::Casting(casting) => Self::Casting(*casting),
            &Pending::ManaColor { slot, ability } => Self::ChangingColor(slot, ability),
            &Pending::Outlet {
                slot,
                ability,
                paid,
            } => Self::Outlet(slot, ability, paid),
            &Pending::ManaPrice {
                slot,
                ability,
                remaining,
            } => Self::Price(slot, ability, remaining),
            Pending::TurningFaceUp {
                slot,
                cost,
                payment,
            } => Self::FacingUp(*slot, *cost, *payment),
            &Pending::CompanionPayment { player, remaining } => Self::Companion(player, remaining),
            &Pending::PayingToAttack { remaining } => Self::Attacking(remaining),
            Pending::None
            | Pending::PlayOrDraw { .. }
            | Pending::Mulligans
            | Pending::Discard
            | Pending::LegendRule { .. }
            | Pending::EnterPayingLife { .. }
            | Pending::DeclareAttackers { .. }
            | Pending::DeclareBlockers { .. }
            | Pending::CombatDamage { .. }
            | Pending::Resolving(_)
            | Pending::StepActions(_)
            | Pending::OrderEntered { .. }
            | Pending::EnterChoosing { .. }
            | Pending::TurnStart(_)
            | Pending::ExactCombatDamage(_)
            | Pending::Companion { .. }
            | Pending::ArrangePiles { .. }
            | Pending::CommandZone { .. }
            | Pending::Exert { .. }
            | Pending::ManaType(_)
            | Pending::EnterPaying { .. }
            | Pending::ManaAction(_) => return None,
        })
    }

    pub fn pending(&self) -> Pending<L> {
        match self {
            Self::Priority(..) => Pending::None,
            Self::Casting(casting) => Pending::Casting(*casting),
            &Self::ChangingColor(slot, ability) => Pending::ManaColor { slot, ability },
            &Self::Outlet(slot, ability, paid) => Pending::Outlet {
                slot,
                ability,
                paid,
            },
            &Self::Price(slot, ability, remaining) => Pending::ManaPrice {
                slot,
                ability,
                remaining,
            },
            Self::FacingUp(slot, cost, payment) => Pending::TurningFaceUp {
                slot: *slot,
                cost: *cost,
                payment: *payment,
            },
            &Self::Companion(player, remaining) => Pending::CompanionPayment { player, remaining },
            &Self::Attacking(remaining) => Pending::PayingToAttack { remaining },
        }
    }
}

/// A mana activation to replay with the replacement choices made so far.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ManaAction<L: Layout> {
    pub start: ManaActionStart<L>,
    pub choice: u16,
    pub record: L::Queue<L::Index, 32>,
}

impl Copy for ManaAction<Small> {}

/// The mana still to add from an ability activated at priority.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ManaProduction<L: Layout = Small> {
    /// Text changes of the ability while its source was still in play.
    pub words: vellum_card::Words,
    /// The colors linked to the source before paying any sacrifice cost.
    pub exiled_colors: u8,
    pub terms: &'static [vellum_card::Term],
    pub multiplier: L::Mana,
    pub fixed: [L::Mana; 6],
    pub type_produced: L::Mana,
    pub produced: u8,
}

/// A choice among the mana kinds an activated or triggered mana ability can add.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ManaType<L: Layout> {
    /// The original source, which may have been sacrificed to activate the ability.
    pub source: ObjectRef<L>,
    pub player: Seat,
    /// The offered kinds, a bit per mana color index.
    pub kinds: u8,
    /// The number of choices left for this term or for triggered additions.
    pub remaining: L::Mana,
    /// The units of the chosen kind added by each answer.
    pub per_choice: L::Mana,
    /// The rest of the activated ability, when this choice contributes to its product.
    pub production: Option<ManaProduction<L>>,
}
