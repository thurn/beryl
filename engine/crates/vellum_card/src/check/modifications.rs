//! What the card table refuses of a continuous effect's modifications: those of a resolving
//! effect, and those every continuous effect checks.

use super::{Checked, Malformed, Scope, both};
use crate::continuous::{
    Governed, MODIFY_PARTS, ManaChange, Modification, RuleChange, SpellCost, When,
};
use crate::effect::Objects;
use crate::filter::Filter;
use crate::ids::Zone;

/// Whether the engine can count the spells a [`Governed::SpellCap`] caps: every spell, which
/// `Count::SpellsCast` counts, or noncreature spells at one, which
/// `TurnFlag::NoncreatureSpellCast` notes.
const fn spell_cap_counted(spells: &Filter, limit: u8) -> bool {
    if let Filter::Not(Filter::Types(types)) = spells {
        return types.0 == crate::Types::CREATURE.0 && limit <= 1;
    }
    matches!(spells, Filter::Any)
}

impl Scope<'_> {
    /// Filters for rules that read a spell on the stack or as a player proposes casting it.
    pub(super) const fn rule_filter(self) -> Checked {
        if let Some(ManaChange::ReplaceIfAtLeast { tapped, .. }) = self.ability.changes_mana() {
            return self.filter(tapped);
        }
        match self.ability.rule() {
            Some(rule) => self.rule(rule),
            None => Ok(()),
        }
    }

    pub(super) const fn rule(self, rule: &RuleChange) -> Checked {
        if !super::valid_rule(Some(rule)) {
            return Err(Malformed::Rules);
        }
        if let Governed::SpellCap { spells, limit } = rule.what {
            return if spell_cap_counted(&spells, limit) {
                self.filter(&spells)
            } else {
                Err(Malformed::SpellCap)
            };
        }
        if let Governed::Counter(Objects::All {
            zone: Zone::Stack,
            filter,
        }) = rule.what
        {
            return self.filter(&filter);
        }
        if let Governed::SpellCosts {
            spells,
            change: SpellCost::MoreBy(amount),
        } = rule.what
        {
            return both(self.filter(&spells), self.amount(amount));
        }
        if let Governed::CastSpells(filter) = rule.what
            && matches!(rule.when, When::Never)
        {
            return self.check_cast_limits(&filter);
        }
        Ok(())
    }

    const fn check_cast_limits(self, filter: &Filter) -> Checked {
        if let Filter::ManaValueGreaterThan(amount) = filter {
            return Scope {
                for_a_player: true,
                ..self
            }
            .amount(amount);
        }
        if let Filter::All(filters) | Filter::AnyOf(filters) = filter {
            let mut i = 0;
            while i < filters.len() {
                if let Err(malformed) = self.check_cast_limits(&filters[i]) {
                    return Err(malformed);
                }
                i += 1;
            }
        }
        Ok(())
    }

    /// The parts of a resolving effect: at least one, each checked.
    pub(super) const fn resolved_modifications(
        self,
        objects: &Objects,
        modifications: &[Modification],
    ) -> Checked {
        let mut checked = match modifications.len() {
            0 => Err(Malformed::NoModification),
            n if n > MODIFY_PARTS => Err(Malformed::Parts),
            _ => super::flanking::grant(self.face, modifications),
        };
        let mut i = 0;
        while i < modifications.len() {
            let part = match modifications[i] {
                Modification::AddChosenColor => Err(Malformed::ChosenColor),
                // "It loses [an ability of its own]": a resolving effect may name an ability
                // of the face of the permanent it is on, as Animate Dead's enters ability
                // does of its enchant ability.
                Modification::LoseAbility(ability) => {
                    if matches!(objects, Objects::This)
                        && ability.index() < self.face.abilities.len()
                    {
                        Ok(())
                    } else {
                        Err(Malformed::Lost)
                    }
                }
                Modification::Control
                | Modification::AddTypes(_)
                | Modification::AddSupertypes(_)
                | Modification::RemoveTypes(_)
                | Modification::SetTypes(_)
                | Modification::AddSubtypeWord(_)
                | Modification::SetSubtypeWord(_)
                | Modification::SetLandTypeWords(_)
                | Modification::AddKeywords(_)
                | Modification::Grant(_)
                | Modification::SetPower(_)
                | Modification::SetPt(..)
                | Modification::ModifyPt(..)
                | Modification::ModifyPtBy(..)
                | Modification::LoseAllAbilities
                | Modification::SetColorWords(_)
                | Modification::AddColorWords(_)
                | Modification::SetBasePt(..)
                | Modification::SwitchPt
                | Modification::AddProtection(_)
                | Modification::GrantEscape
                | Modification::GrantRetrace
                | Modification::AddEveryCreatureType
                | Modification::Lend(_) => self.modification(&modifications[i]),
            };
            checked = both(checked, part);
            i += 1;
        }
        checked
    }

    pub(super) const fn modification(self, modification: &Modification) -> Checked {
        match modification {
            Modification::Grant(grant) if grant.index() >= self.face.grants.len() => {
                Err(Malformed::Grant)
            }
            Modification::SetPower(amount) => self.amount(amount),
            Modification::SetPt(power, toughness)
            | Modification::SetBasePt(power, toughness)
            | Modification::ModifyPtBy(power, toughness) => {
                both(self.amount(power), self.amount(toughness))
            }
            // A resolving effect names an ability of its own permanent's face only of that
            // permanent (`resolved_modifications`).
            Modification::LoseAbility(_) => Err(Malformed::Lost),
            Modification::Lend(lent) => match &lent.from {
                crate::LentFrom::ExiledWithThis(filter) | crate::LentFrom::Graveyards(filter) => {
                    self.filter(filter)
                }
            },
            Modification::Control
            | Modification::AddTypes(_)
            | Modification::AddSupertypes(_)
            | Modification::RemoveTypes(_)
            | Modification::SetTypes(_)
            | Modification::AddSubtypeWord(_)
            | Modification::SetSubtypeWord(_)
            | Modification::SetLandTypeWords(_)
            | Modification::AddKeywords(_)
            | Modification::Grant(_)
            | Modification::ModifyPt(..)
            | Modification::LoseAllAbilities
            | Modification::SetColorWords(_)
            | Modification::AddColorWords(_)
            | Modification::AddChosenColor
            | Modification::SwitchPt
            | Modification::AddProtection(_)
            | Modification::GrantEscape
            | Modification::GrantRetrace
            | Modification::AddEveryCreatureType => Ok(()),
        }
    }
}
