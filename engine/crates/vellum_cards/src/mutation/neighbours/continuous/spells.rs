//! Mutations of per-turn casting limits and spell costs.

use vellum_card::{Filter, Governed, SpellCost};

use super::{Neighbours, costs, filters, leak, operands};

pub(super) fn spell_cap_neighbours(spells: Filter, limit: u8) -> Neighbours<Governed> {
    let mut out: Neighbours<_> = costs::unsigned(limit)
        .map(|limit| (limit.to_string(), Governed::SpellCap { spells, limit }))
        .collect();
    if spells != Filter::Any {
        out.push((
            "all spells".to_owned(),
            Governed::SpellCap {
                spells: Filter::Any,
                limit,
            },
        ));
    }
    out
}

/// The neighbours of a change to what spells cost: its number one higher and one lower, or
/// its amount's neighbours, and its filter's.
pub(super) fn spell_cost_neighbours(spells: Filter, change: SpellCost) -> Neighbours<Governed> {
    let mut out: Neighbours<_> = match change {
        SpellCost::LessBy(amount) | SpellCost::MoreBy(amount) => operands::amounts(*amount)
            .into_iter()
            .map(|(name, amount)| {
                let amount = leak(amount);
                let change = if matches!(change, SpellCost::MoreBy(_)) {
                    SpellCost::MoreBy(amount)
                } else {
                    SpellCost::LessBy(amount)
                };
                (name, Governed::SpellCosts { spells, change })
            })
            .collect(),
        SpellCost::More(n) | SpellCost::Less(n) | SpellCost::AtLeast(n) => {
            let build: fn(u8) -> SpellCost = match change {
                SpellCost::More(_) => SpellCost::More,
                SpellCost::Less(_) => SpellCost::Less,
                SpellCost::AtLeast(_) | SpellCost::LessBy(_) | SpellCost::MoreBy(_) => {
                    SpellCost::AtLeast
                }
            };
            costs::unsigned(n)
                .map(|n| {
                    (
                        n.to_string(),
                        Governed::SpellCosts {
                            spells,
                            change: build(n),
                        },
                    )
                })
                .collect()
        }
    };
    out.extend(
        filters(spells)
            .into_iter()
            .map(|(name, spells)| (name, Governed::SpellCosts { spells, change })),
    );
    out
}
