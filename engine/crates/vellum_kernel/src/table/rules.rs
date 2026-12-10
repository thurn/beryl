//! What the game table says of the rule changes its cards name (`crate::rule_changes`).
//!
//! Implements: none. Reads the rule change index the table builds.

use vellum_card::{Condition, RuleChange, Types};

use super::GameTable;
use crate::rule_changes::{RuleId, RuleKind, Rules};

impl GameTable {
    /// The rule change the game numbered `id`.
    #[inline]
    pub fn rule(&self, id: RuleId) -> &'static RuleChange {
        self.rule_changes.get(id)
    }

    /// The condition of the static ability that makes the rule change `id` for its own
    /// permanent, if it has one: its "as long as".
    #[inline]
    pub fn rule_condition(&self, id: RuleId) -> Option<&'static Condition> {
        self.rule_changes.condition(id)
    }

    /// The number of `rule` in the game, if a card of it names that rule change
    /// ([`vellum_card::Ability::rule`]).
    #[inline]
    pub fn rule_id(&self, rule: &'static RuleChange) -> Option<RuleId> {
        self.rule_changes.id(rule)
    }

    /// The rule changes of `kind` the game's cards can make: what a check of that kind
    /// holds against the rule changes in force, in one AND.
    #[inline]
    pub fn rules_of(&self, kind: RuleKind) -> Rules {
        self.rule_changes.of_kind(kind)
    }

    /// Whether any card can change the number of land plays or where lands can be played from.
    #[inline]
    pub fn changes_land_plays(&self) -> bool {
        self.rule_changes.changes_land_plays()
    }

    /// Whether a rule for players a card of the game can make lets them look at the top card
    /// of their library any time ([`vellum_card::PlayerRules::LOOK_AT_TOP_OF_LIBRARY`]), so
    /// the engine marks those cards known as decisions are built.
    #[inline]
    pub fn looks_at_library_top(&self) -> bool {
        self.rule_changes.looks_at_library_top
    }

    /// The rule changes that govern casting every spell, whatever it is: a check of one of
    /// them in force reads no filter.
    #[inline]
    pub fn rules_of_every_spell(&self) -> Rules {
        self.rule_changes.of_every_spell()
    }

    /// The rule changes that keep creatures from attacking, of either kind
    /// ([`RuleKind::CantAttack`], [`RuleKind::CreaturesCantAttack`]).
    #[inline]
    pub fn rules_restricting_attacks(&self) -> Rules {
        self.rule_changes.restricting_attacks()
    }

    /// The rule changes that stop activating some abilities, of any kind
    /// ([`RuleKind::CantActivateNamed`], [`RuleKind::CantActivateFiltered`],
    /// [`RuleKind::CantActivateMana`]).
    #[inline]
    pub fn rules_prohibiting_activation(&self) -> Rules {
        self.rule_changes.prohibiting_activation()
    }

    /// The rule changes that stop activating the abilities of the permanents of some card types
    /// for each player, whose card types [`GameTable::locked_types`] gives.
    #[inline]
    pub fn rules_locking_types(&self) -> Rules {
        self.rule_changes.locking_types()
    }

    /// The card types of the permanents whose abilities the rule change `id` stops, if it is
    /// one of [`GameTable::rules_locking_types`]; none otherwise.
    #[inline]
    pub fn locked_types(&self, id: RuleId) -> Types {
        self.rule_changes.locked_types(id)
    }

    /// The rule changes that apply to players, which the layers find
    /// ([`RuleKind::of_players`]).
    #[inline]
    pub fn player_rules(&self) -> Rules {
        self.rule_changes.of_players()
    }
}
