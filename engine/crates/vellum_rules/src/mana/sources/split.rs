//! How a player's sources become classes where a class is not simply its sources' count: a
//! stack of more than 255 tokens split into several classes, and the twin classes of one
//! source's two ways to make mana.
//!
//! Implements: none. Groups sources for the mana planner.

use super::{CLASS_CONSUMED, CLASS_RESTRICTED, CLASS_SPLIT, CLASSES, Class};
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
#[cfg(doc)]
use crate::state::State;

/// Adds `class`, with no count yet, for a source whose slot holds `stack` tokens (one for a
/// card): one class of all of them. A stack of more than 255 goes to [`push_split`] where
/// `split` allows it, and otherwise counts as 255, which never says it pays what it cannot.
// Inline always: every payment's source scan pushes each class through it, and a call costs
// the rollout benchmark 0.15% where every stack is one card.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(super) fn push_stack<L: Layout>(
    classes: &mut L::Queue<Class<L>, CLASSES>,
    class: Class<L>,
    stack: u64,
    split: bool,
) -> Result<(), Full> {
    match u8::try_from(stack) {
        Ok(count) => classes.push(Class { count, ..class }),
        Err(_) if split => push_split(classes, class, stack),
        Err(_) => classes.push(Class {
            count: u8::MAX,
            ..class
        }),
    }
}

/// [`push_stack`] of a stack of more than 255 tokens: classes of 255 and one of the rest, each
/// holding the slot ([`CLASS_SPLIT`]). Payment takes each part's taps from the one slot, so
/// together they tap at most the whole stack. Only a `Large` game holds stacks
/// ([`State::multiplicity`]); its table of taps per class has a place per slot, so a stack past
/// that many classes of 255 counts as no more, which never says it pays what it cannot.
#[cold]
#[inline(never)]
fn push_split<L: Layout>(
    classes: &mut L::Queue<Class<L>, CLASSES>,
    class: Class<L>,
    stack: u64,
) -> Result<(), Full> {
    let mut left = stack;
    loop {
        let count = u8::try_from(left).unwrap_or(u8::MAX);
        classes.push(Class {
            count,
            flags: class.flags | CLASS_SPLIT,
            ..class
        })?;
        left -= u64::from(count);
        if left == 0 || classes.len() >= <L::Slot as crate::ids::SlotId>::COUNT {
            return Ok(());
        }
    }
}

/// The count of a source's class that has a twin ([`Class::twin`]): a plan counts the taps of
/// the two together against one count, so a stack of more than 255 such tokens is never split
/// and counts as 255, which never says it pays what it cannot.
pub(super) fn twin_count(stack: u64) -> u8 {
    u8::try_from(stack).unwrap_or(u8::MAX)
}

/// Links each restricted class with the class of its member's unrestricted mana, if it has one,
/// and each consumed class with the class of its member's mana for {T} alone
/// ([`Class::twin`]), once the classes are in their order. The parts of a split stack
/// ([`CLASS_SPLIT`]) hold the same slot but are the same mana, never twins.
pub(super) fn link_twins<L: Layout>(classes: &mut [Class<L>]) {
    for i in 0..classes.len() {
        if !classes[i].is_restricted() && !classes[i].is_consumed() {
            continue;
        }
        let member = classes[i].members;
        let kind = classes[i].flags & (CLASS_RESTRICTED | CLASS_CONSUMED);
        if let Some(j) = (0..classes.len()).find(|&j| {
            j != i
                && classes[j].members == member
                && classes[j].flags & (CLASS_RESTRICTED | CLASS_CONSUMED) != kind
        }) {
            classes[i].twin = u8::try_from(j).expect("a class index");
            classes[j].twin = u8::try_from(i).expect("a class index");
        }
    }
}
