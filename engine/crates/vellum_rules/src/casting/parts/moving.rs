//! Pays cost parts that move their chosen objects and checks whether those moves supply
//! cards for later parts of the same payment.
//!
//! Implements: none. The rules for these parts are implemented in their own modules.

use vellum_kernel::reference::{Graveyard, Hand};

use crate::bitboard::Bitboard;
use crate::card::{Behavior, Castings, CostAction, CostPart, Face, Measure};
use crate::fixed::Full;
use crate::game::{Game, life};
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::replacement::event::{Reason, Sink};
use crate::state::{PayingObjects, StackEntry, StackItem, State, Zone};
use crate::table::{Capability, GameTable};

use super::super::steps::top;
use super::{Chosen, candidates, graveyard_start, itself, remember_cost_pick};

const INLINE_COST_PARTS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CostPartRef(&'static CostPart);

impl Default for CostPartRef {
    fn default() -> Self {
        // The compact queue exposes only entries that have been pushed.
        Self(&CostPart::Life(0))
    }
}

fn moves_to_graveyard(part: &CostPart) -> bool {
    matches!(
        part,
        CostPart::Chosen(CostAction::Sacrifice | CostAction::Discard, _)
    )
}

fn returns_to_hand(part: &CostPart) -> bool {
    matches!(part, CostPart::Chosen(CostAction::ReturnToHand, _))
}

fn supplies_cost_objects(part: &CostPart) -> bool {
    returns_to_hand(part) || moves_to_graveyard(part)
}

pub(super) fn has_moving_parts(face: &Face, costs: Castings) -> bool {
    face.cost_parts(costs).any(supplies_cost_objects)
}

/// Return permanents before paying costs that use cards from hand. Pay sacrifices and
/// discards before exiling cards. [CR 601.2h] lets a player pay these costs "in any order"
/// and says "Partial payments are not allowed."
///
/// [CR 601.2h]: https://yawgatog.com/resources/magic-rules/#R6012h
pub(super) fn ordered_parts(
    face: &Face,
    costs: Castings,
) -> impl Iterator<Item = &'static CostPart> + '_ {
    face.cost_parts(costs)
        .filter(|part| returns_to_hand(part))
        .chain(
            face.cost_parts(costs)
                .filter(|part| moves_to_graveyard(part)),
        )
        .chain(
            face.cost_parts(costs)
                .filter(|part| !supplies_cost_objects(part)),
        )
}

fn collect_parts<L: Layout>(
    parts: impl Iterator<Item = &'static CostPart>,
) -> Result<L::Queue<CostPartRef, INLINE_COST_PARTS>, Full> {
    let mut ordered: L::Queue<CostPartRef, INLINE_COST_PARTS> = Default::default();
    for part in parts {
        ordered.push(CostPartRef(part))?;
    }
    Ok(ordered)
}

pub(super) fn payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    spell: L::Slot,
    face: &Face,
    costs: Castings,
) -> Result<bool, Full> {
    let parts = collect_parts::<L>(ordered_parts(face, costs))?;
    Payment { t, player, spell }.can_finish(s, parts.as_slice())
}

/// Check each offered pick against the rest of the payment before collapsing
/// interchangeable objects. A token can pay a sacrifice but supplies no card to
/// exile. The same applies to a card moved elsewhere by a replacement effect.
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face being cast (see CR 709.3b)"
)]
pub(super) fn completable_choices<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    player: Seat,
    paying: &PayingObjects<L>,
    able: Bitboard<L::Slot>,
) -> Result<Bitboard<L::Slot>, Full> {
    let StackItem::Spell {
        card, face, costs, ..
    } = entry.item
    else {
        return Ok(able);
    };
    let face = t.def(card).face(face);
    if !has_moving_parts(face, costs) {
        return Ok(able);
    }
    let parts = collect_parts::<L>(ordered_parts(face, costs).skip(usize::from(paying.part)))?;
    // The alternative chosen of a choice of costs is paid alone: its objects are not shared
    // out with the other parts'.
    if let Some(CostPartRef(CostPart::OneOf(_))) = parts.as_slice().first() {
        return Ok(able);
    }
    let Some((&CostPartRef(part @ CostPart::Chosen(_, chosen)), tail)) =
        parts.as_slice().split_first()
    else {
        unreachable!("the casting is paying a chosen part");
    };
    if tail.is_empty() {
        return Ok(able);
    }
    let payment = Payment {
        t,
        player,
        spell: itself(entry),
    };
    let mut completable = Bitboard::EMPTY;
    for &slot in s.in_game_order(t, able)?.as_slice() {
        let mut next = *paying;
        next.left -= 1;
        if chosen.zone == Zone::Graveyard {
            remember_cost_pick(s.graveyard(player), &mut next, slot);
        } else {
            next.chosen.insert(slot);
        }
        let rest = able & !next.chosen;
        let can_finish = if supplies_cost_objects(part) {
            payment.choose_moving(s, part, rest, &next, tail)?
        } else {
            let rest = if chosen.zone == Zone::Graveyard {
                let graveyard = s.graveyard(player);
                graveyard[graveyard_start(graveyard, &next)..]
                    .iter()
                    .copied()
                    .filter(|&slot| rest.contains(slot))
                    .collect()
            } else {
                rest
            };
            payment.remaining_fit(
                s,
                tail,
                Some((chosen.zone, u32::from(next.left), rest)),
                next.chosen,
            )?
        };
        if can_finish {
            completable.insert(slot);
        }
    }
    Ok(completable)
}

struct Payment<'a, L: Layout> {
    t: &'a GameTable,
    player: Seat,
    spell: L::Slot,
}

impl<L: Layout> Payment<'_, L> {
    fn can_finish(&self, s: &State<L>, parts: &[CostPartRef]) -> Result<bool, Full> {
        if let Some((&CostPartRef(part @ CostPart::Chosen(action, chosen)), tail)) =
            parts.split_first()
            && supplies_cost_objects(part)
        {
            let Measure::Count(n) = chosen.measure else {
                unreachable!("a spell's moving cost is counted");
            };
            let able = candidates(s, self.t, self.player, self.spell, *action, chosen);
            return self.choose_moving(s, part, able, &PayingObjects::start(0, n), tail);
        }
        self.remaining_fit(s, parts, None, Bitboard::EMPTY)
    }

    /// Search combinations of the current part's picks. Try the actual move on
    /// a scratch state so ownership, merged cards and replacement effects match
    /// what the real payment will do.
    fn choose_moving(
        &self,
        s: &State<L>,
        part: &CostPart,
        mut able: Bitboard<L::Slot>,
        picks: &PayingObjects<L>,
        tail: &[CostPartRef],
    ) -> Result<bool, Full> {
        if s.count_objects(able) < u64::from(picks.left) {
            return Ok(false);
        }
        if tail.is_empty() {
            return Ok(true);
        }
        if picks.left == 0 {
            if picks.chosen.is_empty() {
                return self.can_finish(s, tail);
            }
            let CostPart::Chosen(action, chosen) = *part else {
                unreachable!("a moving cost chooses objects");
            };
            let mut paid = s.clone();
            crate::coverage::without_recording(|| {
                pay_with_all(
                    &mut paid,
                    self.t,
                    &mut Sink::off(),
                    action,
                    &chosen,
                    self.player,
                    picks.chosen,
                )
            })?;
            return self.can_finish(&paid, tail);
        }
        for &slot in s.in_game_order(self.t, able)?.as_slice() {
            able.remove(slot);
            let mut next = *picks;
            next.chosen.insert(slot);
            next.left -= 1;
            if self.choose_moving(s, part, able, &next, tail)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn remaining_fit(
        &self,
        s: &State<L>,
        parts: &[CostPartRef],
        current: Option<(Zone, u32, Bitboard<L::Slot>)>,
        picked: Bitboard<L::Slot>,
    ) -> Result<bool, Full> {
        let mut counted: L::Queue<(Zone, u32, Bitboard<L::Slot>), INLINE_COST_PARTS> =
            Default::default();
        if let Some(current) = current {
            counted.push(current)?;
        }
        for &CostPartRef(part) in parts {
            match part {
                CostPart::Chosen(action, chosen) => {
                    let Measure::Count(n) = chosen.measure else {
                        unreachable!("a spell's chosen costs are counted");
                    };
                    let able =
                        candidates(s, self.t, self.player, self.spell, *action, chosen) & !picked;
                    counted.push((chosen.zone, u32::from(n), able))?;
                }
                CostPart::Life(n) if !life::can_pay(s, self.t, self.player, *n) => {
                    return Ok(false);
                }
                CostPart::Life(_) => {}
                CostPart::PayCounters(kind, _) => {
                    if !super::counter_parts_fit(s, self.t, self.player, *kind, || {
                        parts.iter().map(|part| part.0)
                    }) {
                        return Ok(false);
                    }
                }
                // Some alternative's parts can be paid, each alone.
                CostPart::OneOf(alternatives) => {
                    let words = s.words_of(self.spell);
                    if !alternatives.iter().any(|cost| {
                        crate::casting::cost_choice::parts_payable(
                            s,
                            self.t,
                            self.player,
                            self.spell,
                            cost,
                            words,
                        )
                    }) {
                        return Ok(false);
                    }
                }
                CostPart::This(_)
                | CostPart::Loyalty(_)
                | CostPart::DiscardHand
                | CostPart::Materials(_) => {
                    unreachable!("unsupported spell cost");
                }
            }
        }
        Ok(costs_fit(s, counted.as_slice()))
    }
}

/// Each set of parts that take objects from one zone must have enough distinct
/// objects in their combined candidates to cover all those parts (Hall's theorem).
pub(super) fn costs_fit<L: Layout>(
    s: &State<L>,
    counted: &[(Zone, u32, Bitboard<L::Slot>)],
) -> bool {
    counted
        .iter()
        .enumerate()
        .all(|(index, &(zone, needed, cards))| {
            subsets_fit(s, &counted[index + 1..], zone, needed, cards)
        })
}

fn subsets_fit<L: Layout>(
    s: &State<L>,
    tail: &[(Zone, u32, Bitboard<L::Slot>)],
    zone: Zone,
    needed: u32,
    cards: Bitboard<L::Slot>,
) -> bool {
    s.count_objects(cards) >= u64::from(needed)
        && tail
            .iter()
            .enumerate()
            .all(|(index, &(other_zone, more, others))| {
                other_zone != zone
                    || subsets_fit(s, &tail[index + 1..], zone, needed + more, cards | others)
            })
}

/// Has the source of the ability on top of the stack remember what the creature its cost
/// returns, among `objects`, is attacking, where the ability puts its source onto the
/// battlefield attacking the same one (see [CR 702.49c]): "The creature put onto the
/// battlefield with the ninjutsu ability enters attacking the same player, planeswalker, or
/// battle as the creature that was returned to its owner's hand." Read before the creature
/// moves, since it is a new object in its owner's hand with no combat role (see CR 400.7).
///
/// [CR 702.49c]: https://yawgatog.com/resources/magic-rules/#R70249c
#[cold]
#[inline(never)]
fn remember_attacked<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    objects: Bitboard<L::Slot>,
) -> Result<(), Full> {
    let entry = top(s);
    let Some(source) = entry.source() else {
        return Ok(());
    };
    let enters_attacking = entry.ability_in(t).is_some_and(|ability| {
        matches!(ability.body(), Behavior::Data(effect) if effect.enters_attacking_what_cost_attacked())
    });
    if !enters_attacking || s.object(source.slot).zone() != Zone::Hand {
        return Ok(());
    }
    // Ninjutsu returns one creature, and no cost that enters attacking returns more.
    let target = objects
        .sole()
        .and_then(|slot| s.object(slot).attack_target());
    match target {
        Some(target) => s.remember_cost_attacked(source.slot, target),
        None => Ok(()),
    }
}

/// Does the part's action to all the objects chosen for it, at once.
pub(crate) fn pay_with_all<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    action: CostAction,
    chosen: &Chosen,
    player: Seat,
    objects: Bitboard<L::Slot>,
) -> Result<(), Full> {
    if (action, chosen.zone) == (CostAction::Tap, Zone::Battlefield) {
        // Station's "Tap another untapped creature you control" (see CR 702.184a).
        let mut permanents = s.permanents_in(objects);
        while let Some(permanent) = s.next_permanent(&mut permanents) {
            crate::replacement::event::set_tapped(s, t, sink, permanent, true)?;
        }
        return Ok(());
    }
    let mut game = Game::new(s, t, sink);
    match (action, chosen.zone) {
        (CostAction::Sacrifice, Zone::Battlefield) => {
            let permanents = game.state().permanents_in(objects);
            crate::actions::sacrifice::sacrifice_all(&mut game, permanents)
        }
        (CostAction::ReturnToHand, Zone::Battlefield) => {
            if t.can(Capability::Ninjutsu) {
                remember_attacked(game.state, t, objects)?;
            }
            // See CR 400.3: "it goes to its owner's corresponding zone."
            crate::zones::move_all(&mut game, objects, Zone::Hand, Reason::Effect)
        }
        (CostAction::Discard, Zone::Hand) => {
            // See CR 701.9a: "To discard a card, move it from its owner's hand to
            // that player's graveyard."
            crate::zones::move_all_by(&mut game, player, objects, Zone::Graveyard, Reason::Discard)
        }
        (CostAction::Exile, Zone::Graveyard) => {
            let cards = game.state().cards_in(player, Graveyard).intersect(objects);
            assert_eq!(
                cards.slots(),
                objects,
                "every exile pick is a graveyard card"
            );
            crate::zones::exile_cards_for_cost(&mut game, player, cards)
        }
        (CostAction::Exile, Zone::Hand) => {
            let cards = game.state().cards_in(player, Hand).intersect(objects);
            assert_eq!(cards.slots(), objects, "every exile pick is a card in hand");
            crate::zones::exile_cards_for_cost(&mut game, player, cards)
        }
        // Blight (see CR 701.68a): every counter on the one creature chosen. A cost puts
        // them, not an effect, and the replacements of counters put still apply.
        (CostAction::PutCounters(kind, n), Zone::Battlefield) => {
            let creature = objects
                .sole()
                .and_then(|slot| game.state().permanent_at(slot));
            match creature {
                Some(creature) => {
                    crate::zones::counters::add(&mut game, creature, kind, n.into(), false)
                }
                None => Ok(()),
            }
        }
        _ => unreachable!("the card table refuses a cost the engine cannot pay"),
    }
}

/// Whether the parts of the cost of casting `face` with the options `costs` that each take a
/// number of objects from one zone can all be paid together, each object paying for one part
/// ([CR 601.2h]): "The player pays the total cost. ... Partial payments are not allowed."
/// Abhorrent Oculus cast with escape takes six cards from its caster's graveyard and three
/// others, so it needs nine.
/// [`payable`] answers for each part alone. Here every set of the parts that share a zone
/// must have, among the objects any of them accepts, as many as the set's parts take
/// together. By Hall's theorem that is exactly when the objects can be shared out. A spell
/// has at most a few parts, so the sets are few.
///
/// [CR 601.2h]: https://yawgatog.com/resources/magic-rules/#R6012h
pub(super) fn parts_share_enough<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &Face,
    costs: Castings,
) -> bool {
    const MOST: usize = 8;
    let mut counted: [(Zone, u32, Bitboard<L::Slot>); MOST] =
        [(Zone::Graveyard, 0, Bitboard::EMPTY); MOST];
    let mut len = 0;
    for part in face.cost_parts(costs) {
        if let CostPart::Chosen(action, chosen) = part
            && let Measure::Count(n) = chosen.measure
            && len < MOST
        {
            let cards = candidates(s, t, player, slot, *action, chosen);
            counted[len] = (chosen.zone, u32::from(n), cards);
            len += 1;
        }
    }
    len < 2 || costs_fit(s, &counted[..len])
}
