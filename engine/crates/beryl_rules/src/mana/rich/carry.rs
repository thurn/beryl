//! Carrying out a rich plan: the plain sources it taps and the activations of its sequence,
//! in an order the board allows.
//!
//! Implements: none. Carries out the plans the parent module makes.

use beryl_kernel::{Number, UnsignedNumber};

use crate::card::{AbilityIx, INTRINSIC_MANA, ManaColor, ObjectAbility};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::replacement::event::{self, Sink};
use crate::state::{AbilityRef, PendingTrigger, State, TriggeredAbility};
use crate::table::{Capability, GameTable};

use super::super::pay::{activate_consuming, activate_restricted, human_taps, tapped_source};
use super::super::remembered::{self, Paying};
use super::super::solver::Plan;
use super::super::sources::{Sources, allowed};
use super::super::{CLASSES, KINDS};
use super::{RichActivation, Sequence, Step};

/// Carries out a rich plan's sequence inside the payment's event group (`mana::pay`).
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(in crate::mana) fn pay<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    sources: &Sources<L>,
    plan: &Plan<L>,
    seq: &Sequence<L::Mana>,
    paying: Paying<L>,
) -> Result<[L::Mana; KINDS], Full> {
    let mut spent = seq.final_spend;
    if plan.remembered != 0 {
        for (i, &(at, kind, _)) in sources.remembered().iter().enumerate().rev() {
            if plan.remembered & (1 << i) != 0 {
                remembered::spend(s, t, player, usize::from(at), paying)?;
                spent[usize::from(kind)] = spent[usize::from(kind)]
                    .checked_add(L::Mana::ONE)
                    .ok_or(Full::here())?;
            }
        }
    }
    let human = s.profile().taps_mana == Some(player);
    let mut class_used = [0usize; CLASSES];
    let mut class_slots: Vec<Vec<L::Slot>> = Vec::with_capacity(sources.classes().len());
    for (i, c) in sources.classes().iter().enumerate() {
        let slots = if human {
            human_taps(s, c.members, c.count(), plan.taps[i])?
        } else {
            s.mana_payment_sources(c.members, plan.taps[i])?
        };
        class_slots.push(slots.as_slice().to_vec());
    }
    let mut extra_counts = [0u8; CLASSES];
    for step in &seq.steps {
        extra_counts[usize::from(step.extra)] += 1;
    }
    let mut extra_slots: Vec<Vec<L::Slot>> = Vec::with_capacity(sources.extras.len());
    for (i, e) in sources.extras.iter().enumerate() {
        let slots = if human {
            human_taps(s, e.members, e.count, extra_counts[i])?
        } else {
            s.mana_payment_sources(e.members, extra_counts[i])?
        };
        extra_slots.push(slots.as_slice().to_vec());
    }
    let mut steps = Steps {
        sources,
        slots: extra_slots,
        used: [0usize; CLASSES],
        restricted_spend: seq.restricted_spend,
        spent: &mut spent,
    };
    // A mana ability with a condition, as "Activate only if you control three or more
    // artifacts", is planned as the board stood before the payment (see CR 602.5), so it is
    // activated before any source is sacrificed: the plain sources' sacrifices below, or a
    // later step's. One with no price needs no mana made before it.
    let early = |step: &Step<L::Mana>| {
        let act =
            &sources.extras[usize::from(step.extra)].activations[usize::from(step.activation)];
        act.conditional && act.price.is_zero()
    };
    for step in seq.steps.iter().filter(|step| early(step)) {
        steps.carry_out(s, t, sink, player, paying, step)?;
    }
    for &(ci, color_ix) in &seq.plain {
        let ci = usize::from(ci);
        let c = &sources.classes()[ci];
        let slot = class_slots[ci][class_used[ci]];
        class_used[ci] += 1;
        let color = ManaColor::ALL[usize::from(color_ix)];
        if c.is_restricted() {
            activate_restricted(s, t, sink, tapped_source(s, slot), color)?;
            let last = s.player(player).remembered_mana().len() - 1;
            remembered::spend(s, t, player, last, paying)?;
            steps.spent[usize::from(color_ix)] = steps.spent[usize::from(color_ix)]
                .checked_add(c.amount.into())
                .ok_or(Full::here())?;
        } else {
            activate_consuming(s, t, sink, tapped_source(s, slot), color, c.is_consumed())?;
        }
    }
    for step in seq.steps.iter().filter(|step| !early(step)) {
        steps.carry_out(s, t, sink, player, paying, step)?;
    }
    let rem_spend = steps.restricted_spend;
    debug_assert_eq!(rem_spend, [0; KINDS]);
    for (k, &n) in seq.final_spend.iter().enumerate() {
        if !n.is_zero() {
            s.spend_mana(player, ManaColor::ALL[k], n);
        }
    }
    debug_assert_eq!(s.player(player).mana().amounts(), plan.left);
    Ok(spent)
}

/// The steps of a rich plan's sequence as they are carried out: the permanents each extra
/// class activates, how many of each it has activated, the restricted mana still to spend on
/// the cost, and what has been spent.
struct Steps<'a, L: Layout> {
    sources: &'a Sources<L>,
    slots: Vec<Vec<L::Slot>>,
    used: [usize; CLASSES],
    restricted_spend: [u32; KINDS],
    spent: &'a mut [L::Mana; KINDS],
}

impl<L: Layout> Steps<'_, L> {
    /// Activates the next permanent of `step`'s class for its activation, and spends on the
    /// cost the restricted mana the plan says it spends.
    fn carry_out(
        &mut self,
        s: &mut State<L>,
        t: &GameTable,
        sink: &mut Sink<L>,
        player: Seat,
        paying: Paying<L>,
        step: &Step<L::Mana>,
    ) -> Result<(), Full> {
        let ei = usize::from(step.extra);
        let slot = self.slots[ei][self.used[ei]];
        self.used[ei] += 1;
        let act = &self.sources.extras[ei].activations[usize::from(step.activation)];
        // The plan read the condition before the payment began; nothing it did since may have
        // broken it (see CR 602.5).
        debug_assert!(
            !act.conditional
                || act.ability.is_some_and(|id| {
                    s.abilities(t, slot).any(|(candidate, a)| {
                        candidate == id
                            && allowed(s, t, slot, a, player, || s.ability_words(slot, id))
                    })
                }),
            "a mana ability's condition holds as it is activated"
        );
        let before_rem = s.player(player).remembered_mana().len();
        activate_extra_step(
            s,
            t,
            sink,
            player,
            slot,
            act,
            step.price_spend,
            step.made,
            step.restricted_made,
        )?;
        if act.restricted {
            let after_rem = s.player(player).remembered_mana().len();
            for at in (before_rem..after_rem).rev() {
                let k = s.player(player).remembered_mana()[at].color.index();
                if self.restricted_spend[k] > 0 {
                    remembered::spend(s, t, player, at, paying)?;
                    self.restricted_spend[k] -= 1;
                    self.spent[k] = self.spent[k]
                        .checked_add(L::Mana::ONE)
                        .ok_or(Full::here())?;
                }
            }
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
pub(in crate::mana) fn activate_extra_step<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    slot: L::Slot,
    act: &RichActivation<L::Mana>,
    price_spend: [u32; KINDS],
    made: [L::Mana; KINDS],
    restricted_made: [L::Mana; KINDS],
) -> Result<(), Full> {
    for (k, &n) in price_spend.iter().enumerate() {
        if n > 0 {
            s.spend_mana(
                player,
                ManaColor::ALL[k],
                L::Mana::try_from_i64(n.into()).ok_or(Full::here())?,
            );
        }
    }
    let slot = crate::zones::tokens::stack::split_one(s, slot)?;
    let permanent = tapped_source(s, slot);
    let has_changes =
        act.ability.is_none() && t.can(Capability::ManaChanges) && s.has_mana_changes();
    let changes = if has_changes {
        super::super::changes::matching(s, t, slot)?
    } else {
        super::super::changes::MatchingChanges::default()
    };
    let ability = act.ability.map(|id| {
        s.abilities(t, slot)
            .find(|&(candidate, _)| candidate == id)
            .map(|(_, a)| a)
            .expect("activated mana ability")
    });
    let (card, face) = s.definition(slot).record(t);
    let follow_up = ability.filter(|a| !a.after_mana().is_empty()).map(|a| {
        let id = act.ability.expect("a printed mana ability");
        let index = match id {
            ObjectAbility::Own(i) | ObjectAbility::Merged(_, i) => i,
            ObjectAbility::Granted(_) | ObjectAbility::Lent(..) => AbilityIx::new(0),
        };
        let trigger = PendingTrigger {
            of: AbilityRef {
                source: Some(permanent.into()),
                controller: player.into(),
                ability: TriggeredAbility::own(index),
                card,
                face,
            },
            ..PendingTrigger::default()
        };
        (trigger, a, s.ability_words(slot, id))
    });
    if ability.is_none_or(|a| a.cost().does(crate::card::CostAction::Tap)) {
        event::set_tapped(s, t, sink, permanent, true)?;
    }
    if act.consumed {
        event::move_one(
            s,
            t,
            sink,
            slot,
            crate::state::Zone::Graveyard,
            event::Reason::Sacrifice,
        )?;
    }
    let source: crate::state::ObjectRef<L> = permanent.into();
    match ability {
        None => activate_intrinsic(
            s,
            t,
            sink,
            source,
            player,
            card,
            face,
            act,
            &changes,
            has_changes,
        ),
        Some(ability) => {
            crate::coverage::hit(ability);
            if act.restricted {
                for (k, &n) in restricted_made.iter().enumerate() {
                    for _ in 0..n.to_u64() {
                        remembered::add(s, t, sink, permanent, ability, ManaColor::ALL[k])?;
                    }
                }
            }
            for (k, &n) in made.iter().enumerate() {
                if !n.is_zero() {
                    let added = s.add_mana(player, Some(source), ManaColor::ALL[k], n)?;
                    sink.note_from(Some(source), added);
                }
            }
            if let Some((trigger, ability, words)) = follow_up {
                crate::interpret::after_mana(s, t, sink, trigger, ability, Some(words))
            } else {
                crate::continuous::layers::refresh(s, t, sink)
            }
        }
    }
}

/// Carries out the intrinsic tap ability and the triggered mana it produces.
#[allow(clippy::too_many_arguments)]
fn activate_intrinsic<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    source: crate::state::ObjectRef<L>,
    player: Seat,
    card: L::Card,
    face: crate::card::FaceIx,
    act: &RichActivation<L::Mana>,
    changes: &super::super::changes::MatchingChanges,
    has_changes: bool,
) -> Result<(), Full> {
    let color_ix = act.terms()[0].kinds.trailing_zeros() as usize;
    let color = ManaColor::ALL[color_ix];
    let intrinsic = &INTRINSIC_MANA[color_ix];
    let activation = || PendingTrigger {
        of: AbilityRef {
            source: Some(source),
            controller: player.into(),
            ability: TriggeredAbility::own(AbilityIx::new(u8::MAX)),
            card,
            face,
        },
        ..PendingTrigger::default()
    };
    if changes.multiplier > 1 {
        crate::interpret::mana_ability_multiplied(
            s,
            t,
            sink,
            activation,
            intrinsic,
            color,
            changes.multiplier,
            None,
        )?;
    } else {
        crate::interpret::mana_ability(s, t, sink, activation, intrinsic, color, None)?;
    }
    if has_changes {
        if let Ok(extra) = changes.add_for_single_color(color) {
            super::super::changes::add_extra(s, sink, source, player, extra)?;
        } else {
            // The fixed and type-produced additions can total more than one event holds.
            super::super::changes::add_extra(s, sink, source, player, changes.fixed)?;
            let extra = L::Mana::try_from_u64(changes.type_produced).ok_or(Full::here())?;
            let added = s.add_mana(player, Some(source), color, extra)?;
            sink.note_from(Some(source), added);
        }
    }
    Ok(())
}
