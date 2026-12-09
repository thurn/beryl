//! A cast and its recorded payment commit as one transaction and one log entry.

use std::collections::BTreeSet;

use crate::action::{Adjustment, Destination, Position, SeenObject, Selection};
use crate::change::{Edit, TableEdit};
use crate::payment::{POOL, RecordedPayment, pool};
use crate::state::{Face, Zone};
use crate::{Change, Refusal, Seat, Table};

use super::{AppliedChanges, Presentation, cards, players};

pub(super) fn cast(
    table: &Table,
    by: Seat,
    spell: SeenObject,
    payment: &RecordedPayment,
) -> Result<AppliedChanges, Refusal> {
    if spell.zone != Zone::Hand(by)
        || !table
            .objects
            .get(&spell.id)
            .is_some_and(|card| card.zone == spell.zone && card.face == Face::Front)
    {
        return Err(Refusal::Stale);
    }

    let player = players::player(table, by)?;
    let before = pool(player);
    let mut left = before;
    for (balance, &spent) in left.iter_mut().zip(&payment.floating_spent) {
        *balance = balance.checked_sub(spent).ok_or(Refusal::Stale)?;
    }
    let mut ids = BTreeSet::new();
    for tap in &payment.taps {
        if !ids.insert(tap.source)
            || !table.objects.get(&tap.source).is_some_and(|card| {
                card.zone == Zone::Battlefield && card.controller == by && !card.tapped
            })
            || tap.spent == 0
        {
            return Err(Refusal::Stale);
        }
        let leftover = tap
            .produced
            .checked_sub(tap.spent)
            .ok_or(Refusal::INVALID)?;
        let balance = left
            .get_mut(usize::from(tap.color))
            .ok_or(Refusal::INVALID)?;
        *balance = balance
            .checked_add(u32::from(leftover))
            .ok_or(Refusal::INVALID)?;
    }

    let mut changes = cards::move_cards(
        table,
        &Selection {
            objects: vec![spell.id],
            zone: spell.zone,
        },
        Destination::Zone(Zone::Stack),
        Position::Top,
        None,
        None,
    )?;
    changes.extend(cards::tap(
        table,
        &Selection {
            objects: payment.taps.iter().map(|tap| tap.source).collect(),
            zone: Zone::Battlefield,
        },
        true,
    )?);

    if left != before {
        let mut counters = player.counters.clone();
        for ((name, after), before) in POOL.into_iter().zip(left).zip(before) {
            if after == before {
                continue;
            }
            let after = i32::try_from(after).map_err(|_| Refusal::INVALID)?;
            if let Some(edit) =
                cards::counter_edit(&counters, name, Adjustment::Set(after), i32::MAX)
            {
                counters = edit.after;
            }
        }
        changes.push(Change::SetTable(TableEdit::SetPlayerCounters {
            seat: by,
            edit: Edit {
                before: player.counters.clone(),
                after: counters,
            },
        }));
    }
    Ok(AppliedChanges::presented(
        changes,
        Presentation::PaidCast {
            spell: spell.id,
            payment: payment.clone(),
        },
    ))
}
