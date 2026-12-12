//! Which kinds of rule change apply to players, belong to combat or read their maker.
//!
//! Implements: none. Classifies rule-change kinds for the parent module.

use super::RuleKind;

impl RuleKind {
    /// Whether a change of this kind applies to players, who are found with the layers; a
    /// change of any other kind is asked of the permanent with the ability.
    #[inline]
    pub const fn of_players(self) -> bool {
        matches!(
            self,
            RuleKind::CastOnlyAsSorcery
                | RuleKind::CastAsInstant
                | RuleKind::CantCast
                | RuleKind::CantActivateNamed
                | RuleKind::CantActivateFiltered
                | RuleKind::CantActivateMana
                | RuleKind::CantCastNamed
                | RuleKind::SpellCap
                | RuleKind::SpellsCantBeCountered
                | RuleKind::CantCastFromZone
                | RuleKind::CantEnterFromZone
                | RuleKind::AlternativeCost
                | RuleKind::Player
                | RuleKind::CantPreventDamage
                | RuleKind::SkipStep
                | RuleKind::SpendAsAnyColor
                | RuleKind::CombatLimit
                | RuleKind::AttackCost
                | RuleKind::ExtraLandPlays
                | RuleKind::PlayLandsFrom
                | RuleKind::CastFromLibraryTop
        )
    }

    /// Whether a change of this kind is a combat requirement or restriction, or a cost to
    /// attack, which the declarations of attackers and blockers read (see [CR 508.1c], see
    /// [CR 508.1d], see [CR 509.1b], see [CR 509.1c]).
    ///
    /// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
    /// [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
    /// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
    /// [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
    #[inline]
    pub const fn is_combat(self) -> bool {
        matches!(
            self,
            RuleKind::MustBlock
                | RuleKind::MustBeBlocked
                | RuleKind::BeBlocked
                | RuleKind::NotBlockedByGreaterPower
                | RuleKind::BlockedByAtLeast
                | RuleKind::BlocksOnly
                | RuleKind::MustAttack
                | RuleKind::Goaded
                | RuleKind::Alone
                | RuleKind::CombatLimit
                | RuleKind::AttackCost
        )
    }

    /// The combat kinds asked of the creature they are about ([`RuleKind::is_combat`]): the
    /// kinds read by the combat requirements and restrictions walker. A ban on attacking
    /// uses its own rule set, shared by static and temporary prohibitions.
    pub const OF_A_CREATURE_IN_COMBAT: [RuleKind; 9] = [
        RuleKind::MustBlock,
        RuleKind::MustBeBlocked,
        RuleKind::BeBlocked,
        RuleKind::NotBlockedByGreaterPower,
        RuleKind::BlockedByAtLeast,
        RuleKind::BlocksOnly,
        RuleKind::MustAttack,
        RuleKind::Goaded,
        RuleKind::Alone,
    ];

    /// Whether a resolving effect may start a change of this kind about a permanent
    /// ([`RuleKind::OF_A_CREATURE_IN_COMBAT`] and [`RuleKind::CantAttack`]).
    #[inline]
    pub(super) const fn started_on_a_permanent(self) -> bool {
        matches!(self, RuleKind::CantAttack) || (self.is_combat() && !self.of_players())
    }

    /// Whether a change of this kind reads the permanent that makes it: a value it chose as it
    /// entered, its controller, for whom a filter is read, or the permanent it is attached
    /// to. So only a static ability may make it.
    #[inline]
    pub(super) const fn reads_its_maker(self) -> bool {
        matches!(
            self,
            RuleKind::CantActivateNamed
                | RuleKind::CantActivateFiltered
                | RuleKind::CantActivateMana
                | RuleKind::CantCastNamed
                | RuleKind::AbilityCost
        )
    }
}
