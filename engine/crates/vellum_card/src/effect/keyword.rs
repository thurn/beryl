//! [`KeywordEffect`]: the instructions that a keyword ability, a keyword action or a
//! predefined token type defines, reached through [`Effect::Keyword`].
//!
//! Each walker of [`Effect`] has one arm for [`Effect::Keyword`], which calls a method here,
//! so that adding a variant touches this file, its rendering and its interpreter only.

use crate::counter::CounterKind;
use crate::effect::{Amount, Effect, Operands, Players};

/// An instruction whose rules a keyword ability, a keyword action or a predefined token type
/// defines (CR 701, CR 702, CR 111.10). Bolster is the first; fabricate, exploit, becoming
/// renowned, connive, learn, clash, populate, incubate, creating a token attached to an object,
/// and pairing are to follow, in that order.
#[derive(Clone, Copy, Debug)]
pub enum KeywordEffect {
    /// "[Player] bolsters [count]" (CR 701.39a): the player chooses a creature they control
    /// with the least toughness among creatures they control, or tied for it, as the
    /// instruction resolves, and puts `count` +1/+1 counters on it. The choice is not a
    /// target. Sandsteppe Scavenger, Abzan Skycaptain, Dromoka's Gift.
    Bolster { player: Players, count: Amount },
}

impl KeywordEffect {
    /// Whether carrying it out may ask a player to choose ([`Effect::asks`]).
    pub const fn asks(&self) -> bool {
        match self {
            // Which of the creatures tied for the least toughness.
            KeywordEffect::Bolster { .. } => true,
        }
    }

    /// The expressions it holds ([`Effect::operands`]).
    pub const fn operands(&self) -> Operands<'_> {
        match self {
            KeywordEffect::Bolster { player, count } => Operands {
                players: Some(player),
                amount: Some(count),
                ..Operands::NONE
            },
        }
    }

    /// Whether it may put a permanent onto the battlefield ([`Effect::enters_itself`]).
    pub const fn enters_itself(&self) -> bool {
        match self {
            KeywordEffect::Bolster { .. } => false,
        }
    }

    /// Whether it may make a player draw a card ([`Effect::draws_itself`]).
    pub const fn draws_itself(&self) -> bool {
        match self {
            KeywordEffect::Bolster { .. } => false,
        }
    }

    /// The player who carries it out, for rendering a clause about them.
    pub const fn subject(&self) -> Option<Players> {
        match self {
            KeywordEffect::Bolster { player, .. } => Some(*player),
        }
    }

    /// What the definition check asks of the entry alone, apart from its operands
    /// ([`crate::Malformed`]). Bolster asks nothing more.
    pub const fn check(&self) -> Result<(), crate::Malformed> {
        match self {
            KeywordEffect::Bolster { .. } => Ok(()),
        }
    }

    /// The kind of counter it places on an object or player, if any.
    pub const fn placed_counter(&self) -> Option<CounterKind> {
        match self {
            KeywordEffect::Bolster { .. } => Some(CounterKind::PlusOne),
        }
    }
}

// `Effect::Keyword` holds a reference, so adding it left `Effect` at its size.
const _: () = assert!(size_of::<Effect>() == 176);
