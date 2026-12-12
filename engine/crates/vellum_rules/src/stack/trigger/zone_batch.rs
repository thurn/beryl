//! Matching "one or more" zone-change triggers after a batch moves.
//!
//! Implements: none. Matches triggers under the rules declared by its parent module.

use vellum_kernel::stacks::TriggerBatch as _;

use super::{ability, graveyard, subject::MatchSubject, visit_kind};
use crate::card::{TriggerEvent, Words};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::replacement::event::EventKind;
use crate::state::{AbilityRef, PendingTrigger, State, TriggerInfo, TriggeredAbility, Zone};
use crate::table::{Capability, GameTable};

/// Matches each "one or more cards are put into" listener against all the cards that
/// reached the graveyard after replacements. It fires once if any matches (see [CR 603.2c]):
/// "An ability triggers only once each time its trigger event occurs." The listener sees
/// the game after the event, as other graveyard arrival triggers do (see CR 603.10).
///
/// [CR 603.2c]: https://yawgatog.com/resources/magic-rules/#R6032c
#[cold]
#[inline(never)]
pub(crate) fn match_batched_graveyard<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    moved: &(impl Iterator<Item = (L::Slot, Zone)> + Clone),
    putters: &[(L::Slot, Seat)],
) -> Result<(), Full> {
    if moved.clone().next().is_none() {
        return Ok(());
    }
    visit_kind(
        s,
        t,
        EventKind::PutIntoGraveyard,
        |s, trigger, of, words| {
            if !trigger.batched {
                return Ok(());
            }
            let TriggerEvent::PutIntoGraveyard { from: origin } = trigger.event else {
                return Ok(());
            };
            for (slot, from) in moved.clone() {
                if origin.is_some_and(|origin| origin != from) {
                    continue;
                }
                let object = s.object_ref(slot);
                // The shared graveyard has no owner. Match with the player who put the card
                // there, just as ordinary graveyard arrival triggers do.
                let putter = putters
                    .iter()
                    .find_map(|&(moved, player)| (moved == slot).then_some(player))
                    .filter(|_| !s.has_owner(slot));
                if let Some(player) = putter {
                    if of.source == Some(object) && of.controller.seat() != player {
                        continue;
                    }
                    s.claim(slot, player);
                }
                let source = of.source.map(|source| source.slot);
                let subject = MatchSubject {
                    state: s,
                    table: t,
                    subject: &trigger.subject,
                    source,
                    controller: of.controller.seat(),
                };
                let info = graveyard::arrival(s, object, &trigger.whose, &subject, || {
                    words.unwrap_or_else(|| source.map_or(Words::NONE, |slot| s.words_of(slot)))
                });
                let matched = info.map(|info| queue_batched_zone_trigger(s, t, of, info, words));
                if putter.is_some() {
                    s.disown(slot);
                }
                if matched.transpose()?.unwrap_or(false) {
                    break;
                }
            }
            Ok(())
        },
    )
}

/// Queues one occurrence for each source permanent of a "one or more" ability.
pub(super) fn queue_batched_zone_trigger<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    of: AbilityRef<L, TriggeredAbility>,
    info: TriggerInfo<L>,
    words: Option<Words>,
) -> Result<bool, Full> {
    let mut pending = PendingTrigger {
        of,
        info,
        words: None,
        batch: Default::default(),
    };
    let a = ability(t, &of);
    if !crate::interpret::condition_holds_through(s, t, &pending, a, words) {
        return Ok(false);
    }
    // "This ability triggers only once each turn", as for every other trigger.
    if t.can(Capability::AbilityUsedThisTurn)
        && a.is_once_each_turn()
        && !super::fires::first_this_turn(s, &of)?
    {
        return Ok(false);
    }
    if L::Batch::SUPPORTED {
        let sources = of.source.map_or(1, |source| s.multiplicity(source.slot));
        pending.batch = L::Batch::of(sources, sources > 1).expect("one or more sources");
    }
    if let Some(words) = words {
        pending.words = Some(s.capture_ability_words(words)?);
    }
    s.queue_trigger(pending)?;
    Ok(true)
}
