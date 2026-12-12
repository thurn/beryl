//! Mutations of per-turn casting limits, spell costs and activation costs.

use vellum_card::{AbilityCost, AbilitySources, Filter, Governed, SpellCost};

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

/// The neighbours of "[sources'] activated abilities cost {less} less to activate": one less
/// or one more off, a floor one lower or higher, whether mana abilities cost less too, and
/// the sources of a filter's neighbours.
pub(super) fn ability_cost_neighbours(cost: AbilityCost) -> Neighbours<Governed> {
    let mut out: Neighbours<Governed> = costs::unsigned(cost.less)
        .map(|less| (format!("{less} less"), AbilityCost { less, ..cost }))
        .chain(costs::unsigned(cost.min_mana).map(|min_mana| {
            (
                format!("at least {min_mana} mana"),
                AbilityCost { min_mana, ..cost },
            )
        }))
        .chain(std::iter::once((
            if cost.mana_abilities {
                "not of mana abilities"
            } else {
                "of mana abilities too"
            }
            .to_owned(),
            AbilityCost {
                mana_abilities: !cost.mana_abilities,
                ..cost
            },
        )))
        .map(|(name, cost)| (name, Governed::AbilityCosts(cost)))
        .collect();
    if let AbilitySources::Matching(sources) = cost.sources {
        out.extend(filters(sources).into_iter().map(|(name, sources)| {
            let sources = AbilitySources::Matching(sources);
            (
                name,
                Governed::AbilityCosts(AbilityCost { sources, ..cost }),
            )
        }));
    }
    out
}
