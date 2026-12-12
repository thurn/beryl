//! The reductions static abilities make to what activating other sources' activated abilities
//! costs ([`vellum_card::AbilityCost`]), as "Enchanted artifact's activated abilities cost {2}
//! less to activate." says.
//!
//! Implements: none. Finds the cost reductions that an activation's total cost subtracts.

use vellum_card::{AbilitySources, Governed, ManaCost, Zone};

use super::rule_change::{maker_of, object_rules, own_condition_holds};
use crate::card::{Ability, AbilityKind};
use crate::filter::{self, Evaluate};
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{RuleKind, State};
use crate::table::GameTable;

/// The reductions the static abilities in force make to what activating `ability` of the
/// object in `source` costs `player`: the generic mana they take off, summed, and the
/// greatest floor any of them sets on the mana they leave ([`vellum_card::AbilityCost`]).
/// None, and no search, in a game whose cards make no such reduction.
#[inline]
pub(crate) fn reductions<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    source: L::Slot,
    ability: &Ability,
) -> Reductions {
    let rules = t.rules_of(RuleKind::AbilityCost);
    if rules.is_empty() {
        return Reductions::NONE;
    }
    reductions_in_force(s, t, player, source, ability)
}

/// What [`reductions`] finds: generic mana off, and the least mana left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reductions {
    pub(crate) less: u32,
    pub(crate) min_mana: u8,
}

impl Reductions {
    pub(crate) const NONE: Reductions = Reductions {
        less: 0,
        min_mana: 0,
    };
}

/// [`reductions`] in a game whose cards make one. Each permanent whose static ability makes
/// one reads "you" for its own controller (see [CR 109.5]: "For a static ability, this is the
/// current controller of the object it's on."). A permanent that has lost that ability makes
/// none (see [CR 613.1f]), and one whose condition fails makes none.
///
/// [CR 109.5]: https://yawgatog.com/resources/magic-rules/#R1095
/// [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
#[cold]
#[inline(never)]
fn reductions_in_force<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    source: L::Slot,
    ability: &Ability,
) -> Reductions {
    let rules = t.rules_of(RuleKind::AbilityCost);
    let is_mana = ability.kind() == AbilityKind::Mana;
    let on_battlefield = s.object(source).zone() == Zone::Battlefield;
    let lost = s.abilities_may_be_lost();
    let mut out = Reductions::NONE;
    for (maker, d) in s.permanents_with_derived() {
        for id in object_rules(s, t, maker).common(rules).iter() {
            let rule = t.rule(id);
            let Governed::AbilityCosts(cost) = rule.what else {
                unreachable!("a rule change about what an activation costs");
            };
            if (is_mana && !cost.mana_abilities)
                || !filter::is_for(&rule.players, player, d.controller)
            {
                continue;
            }
            let reaches = match cost.sources {
                AbilitySources::AttachedTo => s.object(maker).attached_to() == Some(source),
                AbilitySources::Matching(sources) => {
                    on_battlefield
                        && sources.matches(s, t, source, d.controller, &s.words_of(maker))
                }
                AbilitySources::Any => true,
                AbilitySources::Named(_) => false,
            };
            if reaches
                && (!lost || maker_of(s, t, maker, id).is_some())
                && own_condition_holds(s, t, maker, id)
            {
                #[cfg(debug_assertions)]
                if let Some((_, ability)) = maker_of(s, t, maker, id) {
                    crate::coverage::hit(ability);
                }
                out.less = out.less.saturating_add(u32::from(cost.less));
                out.min_mana = out.min_mana.max(cost.min_mana);
            }
        }
    }
    out
}

/// The reduction of a cost whose mana is `mana`, X counted as none: the ability's own
/// reduction `own`, then the reductions static abilities make, each only of generic mana
/// (see [CR 118.7a]: "Effects that reduce a cost by an amount of generic mana affect only
/// the generic mana component of that cost."). A floor on the mana those leave limits them alone,
/// as "This effect can't reduce the mana in that cost to less than one mana." says.
///
/// [CR 118.7a]: https://yawgatog.com/resources/magic-rules/#R1187a
pub(crate) fn fixed_reduction(mana: ManaCost, own: u32, rules: Reductions) -> u32 {
    let generic = u32::from(mana.generic);
    let own = own.min(generic);
    let mut more = rules.less.min(generic - own);
    if rules.min_mana > 0 {
        let left = u32::try_from(mana.total(0))
            .unwrap_or(u32::MAX)
            .saturating_sub(own);
        more = more.min(left.saturating_sub(u32::from(rules.min_mana)));
    }
    own + more
}

/// The generic mana of `cost`, the cost of activating `ability` of the object in `source` with
/// X known, once the locked-in `reduction` is taken off. Where a static ability's reduction
/// sets a floor on the mana it leaves and the cost has X, the floor is applied here: the
/// reduction is found as the activation starts, before X is announced. The floor limits the
/// ability's own reduction as well, which no printed card makes meet one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn reduced<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    source: Option<L::Slot>,
    ability: &Ability,
    cost: &ManaCost<u64>,
    reduction: u64,
) -> u64 {
    let after = cost.generic.saturating_sub(reduction);
    let Some(source) = source.filter(|_| ability.cost().mana.x > 0) else {
        return after;
    };
    let floor = reductions(s, t, player, source, ability).min_mana;
    let least = u64::from(floor).saturating_sub(cost.payment_symbols());
    after.max(least.min(cost.generic))
}

/// The mana in the cost of `ability` of the object in `source`, X as printed, once the
/// reductions that static abilities make for `player` are taken off: what a mana ability's
/// price is as the mana that pays a cost is found, where the activation path's
/// [`fixed_reduction`] is not on the way. Power Artifact's "Enchanted artifact's activated
/// abilities cost {2} less to activate." makes "{2}, {T}: Add {C}{C}{C}." cost {1}. The
/// printed mana, and no search, in a game whose cards make no such reduction.
#[inline]
pub(crate) fn reduced_mana<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    source: L::Slot,
    ability: &Ability,
) -> ManaCost {
    let mana = ability.cost().mana;
    if mana.generic == 0 || t.rules_of(RuleKind::AbilityCost).is_empty() {
        return mana;
    }
    let rules = reductions_in_force(s, t, player, source, ability);
    let less = fixed_reduction(mana, 0, rules);
    mana.map_generic(|n| n.saturating_sub(u8::try_from(less).unwrap_or(u8::MAX)))
}
