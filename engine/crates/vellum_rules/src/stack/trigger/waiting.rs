//! The triggered abilities waiting to be put on the stack: which of them a player chooses
//! among next, putting one on the stack, and whether an ability is waiting or already there.
//!
//! Implements: none. Orders waiting triggers under the rules declared by its parent module.

use std::cell::OnceCell;

use super::ability;
use crate::bitboard::Bitboard;
use crate::card::{FaceAbility, TriggerEvent};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, index};
use crate::replacement::event::Sink;
use crate::state::{
    AbilityRef, ObjectRef, PendingTrigger, StackEntry, StackItem, State, TriggerInfo,
    TriggeredAbility,
};
use crate::table::{Capability, GameTable};
use vellum_kernel::stacks::TriggerBatch as _;

/// Threshold above which a batched targeted waiting trigger chooses targets once for the whole
/// batch instead of peeling one copy at a time, preventing `decisions_per_turn` overflow on huge
/// targeted trigger piles while preserving individual CR 603.3d targeting for ordinary counts.
const TARGETED_BATCH_CAP: u64 = 64;

/// Whether a triggered ability that `is` accepts is waiting to be put on the stack or is on it.
pub(crate) fn waiting_or_on_stack<L: Layout>(
    s: &State<L>,
    is: impl Fn(&AbilityRef<L, TriggeredAbility>) -> bool,
) -> bool {
    s.triggers().iter().any(|tr| is(&tr.of))
        || (s.stack().iter())
            .any(|entry| matches!(&entry.item, StackItem::Triggered { of, .. } if is(of)))
}

/// The player who puts the next waiting trigger on the stack, and the triggers they choose
/// from, as indices into the waiting triggers. The player gets one of each set of equivalent
/// triggers (§7.2) unless they asked to order them manually.
///
/// A player whose profile passes on identical triggers (`Profile::passes_identical_triggers`)
/// is also offered only the first of the triggers of one granted ability with no targets
/// ([`same_grant`]), so they put those on the stack in the order they triggered, which is the
/// order of the battlefield, without being asked. The Tabernacle at Pendrell Vale gives each of
/// six creatures an upkeep trigger, which would otherwise be 720 orders for a search to tell
/// apart. Any order is one the player could choose, so every line this allows is legal; a
/// human is always asked.
///
/// [CR 603.3b](https://yawgatog.com/resources/magic-rules/#R6033b): "each player, in APNAP order,
/// puts each triggered ability they control ... on the stack in any order they choose."
pub fn next_to_stack<L: Layout>(
    s: &State<L>,
    t: &GameTable,
) -> Option<(Seat, L::Queue<L::Index, 64>)> {
    let player = s
        .players_in_turn_order(s.players())
        .find(|&p| s.triggers().iter().any(|tr| tr.of.controller.seat() == p))?;
    let mut kept: L::Queue<L::Index, 64> = Default::default();
    let mut firsts: L::Queue<PendingTrigger<L>, 64> = Default::default();
    // Found only once two triggers of one ability have different sources or objects.
    let named = OnceCell::new();
    let batches =
        t.can(Capability::GrantsTriggers) && s.profile().passes_identical_triggers.contains(player);
    let asks_order = s
        .profile()
        .asks_trigger_order
        .is_some_and(|seat| seat == s.decider(player));
    for (i, tr) in s.triggers().iter().enumerate() {
        if tr.of.controller.seat() != player
            || (!asks_order
                && firsts
                    .iter()
                    .any(|k| equivalent(s, &named, k, tr) || (batches && same_grant(t, k, tr))))
        {
            continue;
        }
        // The waiting triggers never exceed the capacity of these lists, and the layout's
        // index names every one.
        firsts.push_bounded(*tr);
        kept.push_bounded(index::<L>(i));
    }
    Some((player, kept))
}

/// Whether `a` and `b` are triggers of the same ability that continuous effects grant
/// permanents ([`super::other_zones::match_granted`]), with the same controller and wording,
/// and the ability has no targets, whatever their sources.
#[cold]
#[inline(never)]
fn same_grant<L: Layout>(t: &GameTable, a: &PendingTrigger<L>, b: &PendingTrigger<L>) -> bool {
    matches!(a.of.ability.face_ability(), Some(FaceAbility::Grant(_)))
        && (a.of.card, a.of.face, a.of.ability, a.of.controller, a.words)
            == (b.of.card, b.of.face, b.of.ability, b.of.controller, b.words)
        && ability(t, &a.of).targets().is_empty()
}

/// Triggers of the same ability from interchangeable sources, on the same event with
/// interchangeable objects, lead to the same game whatever their order (§7.2).
///
/// Two objects are interchangeable here as two candidates are (`engine::collapse`): alike
/// in themselves ([`State::signature`]) and named by no other record of the state
/// ([`State::named`]). A waiting trigger names its own source, so the waiting triggers are
/// held to that rule another way: with one trigger's source and object renamed to the
/// other's and back, they must be the same triggers. Two abilities that each watch one of
/// two twins leave the twins alike; one ability waiting to act on one twin alone tells
/// them apart, as it will once it is on the stack.
fn equivalent<L: Layout>(
    s: &State<L>,
    named: &OnceCell<Bitboard<L::Slot>>,
    a: &PendingTrigger<L>,
    b: &PendingTrigger<L>,
) -> bool {
    if (a.of.card, a.of.face, a.of.ability, a.of.controller)
        != (b.of.card, b.of.face, b.of.ability, b.of.controller)
        || (a.info.subject, a.info.amount, a.words) != (b.info.subject, b.info.amount, b.words)
        || !same_last_known(s, a.info.object, b.info.object)
    {
        return false;
    }
    let pairs = [(a.of.source, b.of.source), (a.info.object, b.info.object)];
    if pairs.iter().all(|(x, y)| x == y) {
        return true;
    }
    let named = *named.get_or_init(|| s.named_apart_from_waiting_triggers());
    let alike = |x: L::Slot, y: L::Slot| {
        !named.contains(x) && !named.contains(y) && s.signature(x) == s.signature(y)
    };
    let interchangeable = |&(x, y): &(Option<ObjectRef<L>>, Option<ObjectRef<L>>)| match (x, y) {
        (Some(x), Some(y)) => x == y || alike(x.slot, y.slot),
        _ => x == y,
    };
    if !pairs.iter().all(interchangeable) {
        return false;
    }
    // The renaming that makes each trigger the other: an object of a pair for its partner.
    let renamed = |r: Option<ObjectRef<L>>| {
        let partner = |&(x, y): &(Option<ObjectRef<L>>, Option<ObjectRef<L>>)| match r {
            _ if x == y => None,
            r if r == x => Some(y),
            r if r == y => Some(x),
            _ => None,
        };
        pairs.iter().find_map(partner).unwrap_or(r)
    };
    let rename = |tr: &PendingTrigger<L>| PendingTrigger {
        of: AbilityRef {
            source: renamed(tr.of.source),
            ..tr.of
        },
        info: TriggerInfo {
            object: renamed(tr.info.object),
            ..tr.info
        },
        words: tr.words,
        batch: tr.batch,
    };
    // It is one renaming only if it makes each of the other: a creature that saw itself
    // enter is no twin of one that saw another.
    if rename(a) != *b || rename(b) != *a {
        return false;
    }
    let waiting = s.triggers();
    let count = |tr: &PendingTrigger<L>| waiting.iter().filter(|w| *w == tr).count();
    waiting.iter().all(|tr| {
        let other = rename(tr);
        other == *tr || count(tr) == count(&other)
    })
}

/// Whether `beneath`, the entry under the top of the stack, is the same trigger again as `top`:
/// both triggered abilities of the same card, face and ability with the same controller, the
/// same X and the same targets, from the same source or from two sources alike in themselves
/// ([`State::signature`]). Two triggers of one ability that continuous effects grant
/// permanents, with no targets, are the same trigger again whatever their sources, as
/// [`next_to_stack`] puts them on the stack unasked. It decides only whether a player who passed on `top` is asked
/// again before `beneath` resolves (`Profile::passes_identical_triggers`), and a pass is always
/// legal, so it need not be the exact equivalence of waiting triggers ([`next_to_stack`]).
///
/// See [CR 117.3d](https://yawgatog.com/resources/magic-rules/#R1173d): "If a player has
/// priority and chooses not to take any actions, that player passes."
#[cold]
#[inline(never)]
pub(crate) fn same_trigger_again<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    top: &StackEntry<L>,
    beneath: &StackEntry<L>,
) -> bool {
    let (StackItem::Triggered { of: a, .. }, StackItem::Triggered { of: b, .. }) =
        (&top.item, &beneath.item)
    else {
        return false;
    };
    let alike = |x: ObjectRef<L>, y: ObjectRef<L>| {
        x == y || (s.is_current(x) && s.is_current(y) && s.signature(x.slot) == s.signature(y.slot))
    };
    (a.card, a.face, a.ability, a.controller) == (b.card, b.face, b.ability, b.controller)
        && (top.x, top.words) == (beneath.x, beneath.words)
        && top.targets.as_slice() == beneath.targets.as_slice()
        && (!t.can(crate::table::Capability::DividesDamage)
            || s.stack_damage_shares(s.stack().len() - 1)
                == s.stack_damage_shares(s.stack().len() - 2))
        && (match (a.source, b.source) {
            (Some(x), Some(y)) => alike(x, y),
            (x, y) => x == y,
        } || (t.can(Capability::GrantsTriggers)
            && matches!(a.ability.face_ability(), Some(FaceAbility::Grant(_)))
            && top.targets.is_empty()))
}

/// Whether two objects that triggers name were alike as they last existed on the
/// battlefield, where either has left it and has last-known information.
fn same_last_known<L: Layout>(
    s: &State<L>,
    a: Option<ObjectRef<L>>,
    b: Option<ObjectRef<L>>,
) -> bool {
    let known = |r: Option<ObjectRef<L>>| r.and_then(|r| s.last_known(r));
    match (known(a), known(b)) {
        (None, None) => true,
        (Some(x), Some(y)) => x.alike(y),
        _ => false,
    }
}

/// Puts the waiting trigger at `index` on the stack ([CR 603.3]): "The ability becomes the topmost
/// object on the stack." Then its targets are chosen, through the casting machine (CR 603.3d).
///
/// [CR 603.3]: https://yawgatog.com/resources/magic-rules/#R6033
pub fn put_on_stack<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    index: L::Index,
) -> Result<(), Full> {
    let idx: usize = index.into();
    let tr = if L::Batch::SUPPORTED {
        let pending = &s.triggers()[idx];
        let a = ability(t, &pending.of);
        let targeted = !a.targets().is_empty() || a.modes().is_some();
        let count = pending.batch.count();
        if targeted && count > 1 && count <= TARGETED_BATCH_CAP {
            // Peel one copy so each targeted trigger chooses its own targets (CR 603.3d).
            s.peel_trigger(idx)
        } else {
            s.take_trigger(idx)
        }
    } else {
        s.take_trigger(idx)
    };
    // An enters ability's X is its spell's (see CR 107.3m), a "becomes monstrous" ability's
    // is the monstrosity's (see CR 701.37c), and a "when you cycle" ability's is the X paid
    // in the cycling cost (see CR 702.29c), captured as it triggered.
    let entering = (ability(t, &tr.of).trigger()).is_some_and(|trigger| {
        trigger.is_this(TriggerEvent::Enters)
            || trigger.is_this(TriggerEvent::EntersUntapped)
            || trigger.is_this(TriggerEvent::BecomesMonstrous)
            || trigger.event == TriggerEvent::Cycles
    });
    s.put_on_stack_with_words(
        sink,
        StackEntry {
            x: if entering {
                tr.info.amount
            } else {
                <L::Count as vellum_kernel::Number>::ZERO
            },
            batch: tr.batch,
            ..StackEntry::new(StackItem::Triggered {
                of: tr.of,
                info: tr.info,
            })
        },
        tr.words,
    )?;
    crate::casting::target_trigger(s, t, sink)
}
