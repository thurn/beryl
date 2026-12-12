//! The hash of a pending question, in the format the benchmark pins read.
//! Implements: none. Hashes what the kernel stores.

use super::{FaceUpPayment, Pending};
use crate::layout::Layout;

// The original derived hash wrote each variant's tag as an isize. The enum now has a
// byte-sized tag in memory, but the benchmark pins still read the original hash format.
impl<L: Layout> std::hash::Hash for Pending<L> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        match self {
            Self::None => 0_isize.hash(state),
            Self::PlayOrDraw { chooser } => (1_isize, chooser).hash(state),
            Self::Mulligans => 2_isize.hash(state),
            Self::Discard => 3_isize.hash(state),
            Self::LegendRule { kept } => (4_isize, kept).hash(state),
            Self::EnterPayingLife { slot, life } => (5_isize, slot, life).hash(state),
            Self::DeclareAttackers { attacker } => (6_isize, attacker).hash(state),
            // `done` is always empty in a game of two, whose hash is therefore unchanged.
            Self::DeclareBlockers { blocker, done } => {
                (7_isize, blocker).hash(state);
                if !done.is_empty() {
                    done.hash(state);
                }
            }
            Self::CombatDamage {
                source,
                done,
                lethal,
            } => {
                (8_isize, source, done, lethal).hash(state);
            }
            Self::Casting(casting) => (9_isize, casting).hash(state),
            Self::Resolving(resolving) => (10_isize, resolving).hash(state),
            Self::StepActions(resolving) => (11_isize, resolving).hash(state),
            Self::TurnStart(resolving) => (17_isize, resolving).hash(state),
            Self::TurningFaceUp {
                slot,
                cost,
                payment: FaceUpPayment::Mana(remaining),
            } if cost.parts().is_empty() => (13_isize, slot, remaining).hash(state),
            Self::TurningFaceUp {
                slot,
                cost,
                payment,
            } => {
                (13_isize, slot, cost, payment).hash(state);
            }
            Self::OrderEntered { group } => (14_isize, group).hash(state),
            Self::EnterChoosing {
                slot,
                page,
                pay_life,
            } => {
                (15_isize, slot, page, pay_life).hash(state);
            }
            Self::ManaColor { slot, ability } => (16_isize, slot, ability).hash(state),
            Self::ExactCombatDamage(dividing) => (18_isize, dividing).hash(state),
            Self::Companion { chooser } => (19_isize, chooser).hash(state),
            Self::CompanionPayment { player, remaining } => {
                (20_isize, player, remaining).hash(state);
            }
            Self::ArrangePiles { group } => (21_isize, group).hash(state),
            Self::ManaType(choice) => (22_isize, choice).hash(state),
            Self::PayingToAttack { remaining } => (23_isize, remaining).hash(state),
            Self::ManaPrice {
                slot,
                ability,
                remaining,
            } => (24_isize, slot, ability, remaining).hash(state),
            Self::Outlet {
                slot,
                ability,
                paid,
            } => (25_isize, slot, ability, paid).hash(state),
            Self::ManaAction(action) => (27_isize, action).hash(state),
            Self::EnterPaying {
                slot,
                pay_life,
                picked,
            } => (26_isize, slot, pay_life, picked).hash(state),
            Self::CommandZone { chosen } => (28_isize, chosen).hash(state),
            Self::Exert { attacker } => (29_isize, attacker).hash(state),
        }
    }
}
