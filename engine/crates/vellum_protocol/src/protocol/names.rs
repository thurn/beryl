//! The engine's enums mirrored under the protocol's wire names.

use serde::{Deserialize, Serialize};
use vellum_card::{
    CounterKind, DecisionKind, Keywords, ManaColor, TurnStep, Types, Zone, counter_kinds,
};
use vellum_kernel::decision::StallReason;
use vellum_kernel::event::Reason;
use vellum_kernel::state::MulliganStatus;

/// The engine's enums, mirrored so the protocol owns its wire names.
macro_rules! mirror {
    ($(#[$meta:meta])* $name:ident from $engine:ty { $($variant:ident),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub enum $name {
            $($variant),*
        }

        impl From<$engine> for $name {
            fn from(v: $engine) -> Self {
                match v {
                    $(<$engine>::$variant => $name::$variant),*
                }
            }
        }

        impl From<$name> for $engine {
            fn from(v: $name) -> Self {
                match v {
                    $($name::$variant => <$engine>::$variant),*
                }
            }
        }
    };
}

mirror! {
    /// What is being decided ([`DecisionKind`]).
    Kind from DecisionKind {
        Priority, PlayOrDraw, KeepOrMulligan, TriggerOrder, Attacker, AttackTarget, Blocker,
        BlockTarget, DamageDivision, X, TargetCount, Target, PaymentPlan, ManaPayment, CastOffer,
        YesNo, ChooseObject, ChooseUpTo, Mode,
    }
}

mirror! {
    /// A step of the turn ([`TurnStep`]).
    Step from TurnStep {
        Untap, Upkeep, Draw, PrecombatMain, BeginningOfCombat, DeclareAttackers,
        DeclareBlockers, FirstStrikeDamage, CombatDamage, EndOfCombat, PostcombatMain, End,
        Cleanup,
    }
}

mirror! {
    /// A player's mulligan declaration this round ([`MulliganStatus`]).
    Declaration from MulliganStatus { Undeclared, WillMulligan, Kept, WillFreeMulligan }
}

/// A zone on the wire. Only manual tables show the sideboard during play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ZoneName {
    Library,
    Hand,
    Battlefield,
    Graveyard,
    Exile,
    Stack,
    Nowhere,
    Sideboard,
    /// Part of a merged permanent, under or over the card in the permanent's own slot
    /// ([CR 731.2](https://yawgatog.com/resources/magic-rules/#R7312)).
    Merged,
    /// The command zone of a Commander game, where each commander starts
    /// ([CR 903.6](https://yawgatog.com/resources/magic-rules/#R9036)).
    Command,
}

impl From<Zone> for ZoneName {
    fn from(zone: Zone) -> Self {
        match zone {
            Zone::Library => Self::Library,
            Zone::Hand => Self::Hand,
            Zone::Battlefield => Self::Battlefield,
            Zone::Graveyard => Self::Graveyard,
            Zone::Exile => Self::Exile,
            Zone::Stack => Self::Stack,
            Zone::Nowhere => Self::Nowhere,
            Zone::Merged => Self::Merged,
            Zone::Command => Self::Command,
        }
    }
}

impl TryFrom<ZoneName> for Zone {
    type Error = &'static str;

    fn try_from(zone: ZoneName) -> Result<Self, Self::Error> {
        Ok(match zone {
            ZoneName::Library => Self::Library,
            ZoneName::Hand => Self::Hand,
            ZoneName::Battlefield => Self::Battlefield,
            ZoneName::Graveyard => Self::Graveyard,
            ZoneName::Exile => Self::Exile,
            ZoneName::Stack => Self::Stack,
            ZoneName::Nowhere => Self::Nowhere,
            ZoneName::Merged => Self::Merged,
            ZoneName::Command => Self::Command,
            ZoneName::Sideboard => return Err("the engine has no sideboard zone"),
        })
    }
}

mirror! {
    /// Why an object changed zones ([`Reason`]).
    Why from Reason {
        Play, Draw, Discard, RandomDiscard, Destroy, Sacrifice, StateBased, Exile, Created, Return, Effect,
        Cast, Counter, Resolve, Mill, Companion, HiddenPick,
    }
}

/// Mirrors the kinds of counter from their one list (`vellum_card::counter_kinds`).
macro_rules! counters {
    ($($(#[$doc:meta])* $variant:ident = $name:literal),* $(,)?) => {
        mirror! {
            /// A kind of counter ([`CounterKind`]).
            Counter from CounterKind { $($variant),* }
        }
    };
}

counter_kinds!(counters);

impl Counter {
    /// The protocol kind for a counter with this printed name.
    pub fn named(name: &str) -> Option<Self> {
        CounterKind::named(name).map(Self::from)
    }

    /// Its name in the rules, as in `"burden"` or `"+1/+1"`.
    pub fn name(self) -> &'static str {
        CounterKind::from(self).name()
    }

    /// The count and kind in Arena's inspector wording: `"1 Burden Counter"`, `"2 Burden Counters"`.
    pub fn count_label(self, count: i64) -> String {
        let name = match self.name() {
            "+1/+1" => "+1/+1".to_owned(),
            "-1/-1" => "\u{2212}1/\u{2212}1".to_owned(),
            other => title_case_words(other),
        };
        let noun = if count == 1 { "Counter" } else { "Counters" };
        format!("{count} {name} {noun}")
    }
}

fn title_case_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, word) in text.split(' ').enumerate() {
        if index > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            for upper in first.to_uppercase() {
                out.push(upper);
            }
            out.push_str(chars.as_str());
        }
    }
    out
}

mirror! {
    /// Why the engine gave up on a game ([`StallReason`]).
    Stall from StallReason { DecisionsPerTurn, Turns, StateBasedIterations, Capacity }
}

mirror! {
    /// A type of mana ([`ManaColor`]).
    Mana from ManaColor { White, Blue, Black, Red, Green, Colorless }
}

/// A card type (CR 300.1), those the implemented cards use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CardType {
    Artifact,
    Creature,
    Enchantment,
    Instant,
    Land,
    Planeswalker,
    Sorcery,
}

/// A keyword ability a permanent can show (CR 702), those implemented permanents use in combat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Keyword {
    FirstStrike,
    Flying,
    Reach,
    Vigilance,
    Shadow,
}

impl Keyword {
    pub const ALL: [(Keywords, Keyword); 5] = [
        (Keywords::FIRST_STRIKE, Keyword::FirstStrike),
        (Keywords::FLYING, Keyword::Flying),
        (Keywords::REACH, Keyword::Reach),
        (Keywords::VIGILANCE, Keyword::Vigilance),
        (Keywords::SHADOW, Keyword::Shadow),
    ];
}

impl CardType {
    pub const ALL: [(Types, CardType); 7] = [
        (Types::ARTIFACT, CardType::Artifact),
        (Types::CREATURE, CardType::Creature),
        (Types::ENCHANTMENT, CardType::Enchantment),
        (Types::INSTANT, CardType::Instant),
        (Types::LAND, CardType::Land),
        (Types::PLANESWALKER, CardType::Planeswalker),
        (Types::SORCERY, CardType::Sorcery),
    ];
}

#[cfg(test)]
mod tests {
    use super::Counter;

    #[test]
    fn counter_count_label_uses_arena_singular_and_plural_names() {
        assert_eq!(Counter::Burden.count_label(1), "1 Burden Counter");
        assert_eq!(Counter::Burden.count_label(2), "2 Burden Counters");
        assert_eq!(Counter::Charge.count_label(2), "2 Charge Counters");
        assert_eq!(
            Counter::FirstStrike.count_label(1),
            "1 First Strike Counter"
        );
        assert_eq!(Counter::PlusOne.count_label(1), "1 +1/+1 Counter");
        assert_eq!(
            Counter::PlusOne.count_label(3_000_000_000),
            "3000000000 +1/+1 Counters"
        );
        assert_eq!(
            Counter::MinusOne.count_label(2),
            "2 \u{2212}1/\u{2212}1 Counters"
        );
    }
}
