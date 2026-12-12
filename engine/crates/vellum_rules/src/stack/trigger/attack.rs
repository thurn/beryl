//! Matches a declaration of attackers: "whenever [subject] attacks", "whenever [whose]
//! attack" and "whenever [subject] attacks alone".
//!
//! Implements: CR 506.5, CR 702.83b

use crate::card::{Subject, Trigger, Words};
use vellum_kernel::Number as _;
use vellum_kernel::listener::AttackTrigger;

use super::subject::MatchSubject;
use crate::bitboard::Bitboard;
use crate::filter::is_for;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::TriggerInfo;

/// Whether `trigger`, an attack trigger of a source controlled by `you`, fires as `player`
/// declares `attackers`, and with what object, player and amount.
#[allow(clippy::too_many_arguments)]
pub(super) fn attack_trigger<L: Layout>(
    subject: &MatchSubject<L>,
    trigger: &Trigger,
    kind: AttackTrigger,
    you: Seat,
    player: Seat,
    attackers: Bitboard<L::Slot>,
    words: impl Fn() -> Words,
) -> Result<Option<TriggerInfo<L>>, Full> {
    let s = subject.state;
    let whose = |player: Seat| is_for(&trigger.whose, player, you);
    Ok(match kind {
        AttackTrigger::Attacks => {
            let host = match trigger.subject {
                Subject::AttachedTo => subject.attached_host(),
                // A filter that accepts one creature at most of each player's, as "your
                // Ring-bearer" does (the card table accepts no other).
                Subject::A(_) => {
                    let words = words();
                    attackers
                        .filter(|slot| subject.matches(s.object_ref(slot), || words))
                        .sole()
                }
                Subject::This
                | Subject::Another(_)
                | Subject::AttackingYouOrYourPlaneswalkers
                | Subject::Carried(_)
                | Subject::ThisOr(_) => subject.source,
            };
            // The player the creature attacks, or the controller of the planeswalker it attacks,
            // is recorded now for `vellum_card::Players::DefendingPlayer`: see CR 508.5, by which
            // that player stays "the player that creature was attacking before it was removed
            // from combat".
            host.filter(|&slot| attackers.contains(slot)).map(|slot| {
                let defending = s.defending_player(slot).unwrap_or(you);
                TriggerInfo::new(Some(s.object_ref(slot)), defending, L::Count::ZERO)
            })
        }
        AttackTrigger::PlayerAttacks if whose(player) => {
            let attacking = subject.count(attackers, &words());
            if attacking > 0 {
                let count = i64::try_from(attacking)
                    .ok()
                    .and_then(L::Count::try_from_i64)
                    .ok_or(Full::here())?;
                Some(TriggerInfo::new(None, player, count))
            } else {
                None
            }
        }
        // [CR 506.5]: "A creature attacks alone if it's the only creature declared as an
        // attacker during the declare attackers step." `attackers` are the creatures declared,
        // never one put onto the battlefield attacking (see CR 508.4), and this event is raised
        // once per declaration, so a later combat phase is matched again ([CR 702.83b]): "A
        // creature 'attacks alone' if it's the only creature declared as an attacker in a given
        // combat phase." A stack of tokens in one slot counts every token, so it never attacks
        // alone.
        //
        // [CR 506.5]: https://yawgatog.com/resources/magic-rules/#R5065
        // [CR 702.83b]: https://yawgatog.com/resources/magic-rules/#R70283b
        AttackTrigger::AttacksAlone if whose(player) && s.count_objects(attackers) == 1 => {
            let Some(slot) = attackers.sole() else {
                return Ok(None);
            };
            let object = s.object_ref(slot);
            subject
                .matches(object, words)
                .then(|| TriggerInfo::new(Some(object), player, L::Count::ZERO))
        }
        AttackTrigger::PlayerAttacks | AttackTrigger::AttacksAlone => None,
    })
}
