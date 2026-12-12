//! [`super::RuleChange::words`]'s phrases for the kinds of rule a card may change.

use super::{Governed, PlayerRules, SpellCost};
use crate::characteristics::Types;
use crate::filter::Filter;

pub(super) fn cost_words(spells: &str, change: SpellCost) -> String {
    match change {
        SpellCost::More(n) => format!("paying {n} more for {spells}"),
        SpellCost::Less(n) => format!("paying {n} less for {spells}"),
        SpellCost::MoreBy(_) => format!("paying more for {spells} by a count"),
        SpellCost::LessBy(_) => format!("paying less for {spells} by a count"),
        SpellCost::AtLeast(n) => format!("paying at least {n} for {spells}"),
    }
}

/// [`RuleChange::words`] of the rules that apply to the player directly.
pub(super) fn player_words(changes: PlayerRules) -> String {
    if changes == PlayerRules::ONE_DRAW_EACH_TURN {
        return "unable to draw more than one card each turn".to_owned();
    }
    let mut rules = Vec::new();
    for (rule, words) in [
        (PlayerRules::NO_MAXIMUM_HAND_SIZE, "no maximum hand size"),
        (
            PlayerRules::ONE_DRAW_EACH_TURN,
            "a limit of one draw each turn",
        ),
        (
            PlayerRules::LIFE_CANT_CHANGE,
            "a life total that can't change",
        ),
        (
            PlayerRules::PROTECTION_FROM_EVERYTHING,
            "protection from everything",
        ),
        (PlayerRules::HEXPROOF, "hexproof"),
    ] {
        if changes.contains(rule) {
            rules.push(words.to_owned());
        }
    }
    let colors = changes.hexproof_colors();
    if !colors.is_empty() {
        rules.push(crate::render::words::hexproof_from(colors));
    }
    if rules.is_empty() {
        "with no change to themselves".to_owned()
    } else {
        format!("with {}", crate::render::words::list(&rules, "and"))
    }
}

/// [`RuleChange::words`] of a combat requirement, restriction or cost to attack.
pub(super) fn combat_words(what: Governed) -> String {
    match what {
        Governed::MustBlock(_) => {
            "with creatures that all creatures able to block must block".to_owned()
        }
        Governed::MustBeBlocked(_) => "with creatures that must be blocked if able".to_owned(),
        Governed::BeBlocked(_) => "with creatures that can't be blocked".to_owned(),
        Governed::NotBlockedByGreaterPower(_) => {
            "with creatures that creatures with greater power can't block".to_owned()
        }
        Governed::BlockedByAtLeast { blockers, .. } => {
            format!("with creatures that can't be blocked by fewer than {blockers} creatures")
        }
        Governed::BlocksOnly { .. } => {
            "with creatures restricted in what they can block".to_owned()
        }
        Governed::MustAttack(_) => "with creatures that attack each combat if able".to_owned(),
        Governed::AttacksPlayerIfAble(_) => {
            "with creatures that attack a player this turn if able".to_owned()
        }
        Governed::Goaded => "with goaded creatures".to_owned(),
        Governed::Alone { .. } => "with creatures that can't attack or block alone".to_owned(),
        Governed::CombatLimit {
            attackers,
            blockers,
        } => {
            let limit = |n: Option<u8>, verb| n.map(|n| format!("at most {n} {verb}")).into_iter();
            let limits: Vec<String> = limit(attackers, "attacking")
                .chain(limit(blockers, "blocking"))
                .collect();
            format!("with {} creatures each combat", limits.join(" and "))
        }
        Governed::AttackCost(cost) => {
            format!("attacked only by creatures whose controller pays {cost:?} for each")
        }
        Governed::CastSpells(_)
        | Governed::SpellCap { .. }
        | Governed::CastNamed(_)
        | Governed::CastFromZone { .. }
        | Governed::EnterFromZone { .. }
        | Governed::TakeStep(_)
        | Governed::ActivateLoyaltyAbilities(_)
        | Governed::Block(_)
        | Governed::UntapInUntapStep(_)
        | Governed::BlockAnyNumber(_)
        | Governed::Attack { .. }
        | Governed::ActivateAbilities { .. }
        | Governed::Counter(_)
        | Governed::PreventDamage
        | Governed::SpellCosts { .. }
        | Governed::AbilityCosts(_)
        | Governed::AlternativeCost { .. }
        | Governed::Player(_)
        | Governed::ExtraLandPlays(_)
        | Governed::PlayLandsFrom(_)
        | Governed::CastFromLibraryTop(_)
        | Governed::SpendAsAnyColor(_) => unreachable!("a combat rule"),
    }
}

/// The spells a filter accepts, in a word or two.
pub(super) fn spells(filter: Filter) -> &'static str {
    match filter {
        Filter::Any => "spells",
        Filter::Types(types) if types == Types::SORCERY => "sorceries",
        Filter::Types(types) if types == Types::INSTANT => "instants",
        Filter::Types(types) if types == Types::CREATURE => "creature spells",
        Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::SubtypeWord(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Tapped
        | Filter::Token
        | Filter::Commander
        | Filter::Named(_)
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::ManaValueAtMost(_)
        | Filter::ManaCostIs(_)
        | Filter::PowerAtMost(_)
        | Filter::PowerAtLeast(_)
        | Filter::ToughnessAtMost(_)
        | Filter::ManaValueAtMostX
        | Filter::Keywords(_)
        | Filter::ManaValueAtMostPower
        | Filter::PowerLessThanThis
        | Filter::Renowned
        | Filter::Saddled
        | Filter::Unpaired
        | Filter::RingBearer(_)
        | Filter::FaceDown
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::Not(_)
        | Filter::All(_)
        | Filter::AnyOf(_)
        | Filter::InZone(_) => "some spells",
    }
}
