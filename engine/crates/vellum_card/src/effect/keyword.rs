//! [`KeywordEffect`]: the instructions that a keyword ability, a keyword action or a
//! predefined token type defines, reached through [`Effect::Keyword`].
//!
//! Each walker of [`Effect`] has one arm for [`Effect::Keyword`], which calls a method here,
//! so that adding a variant touches this file, its rendering and its interpreter only.

use crate::counter::CounterKind;
use crate::effect::{Amount, Effect, Objects, Operands, Players};

/// An instruction whose rules a keyword ability, a keyword action or a predefined token type
/// defines (CR 701, CR 702, CR 111.10). Bolster is the first; fabricate, exploit, becoming
/// renowned, connive, learn, clash, populate, incubate, creating a token attached to an object,
/// and pairing are to follow, in that order. Face-down exile and the exile replacement of a
/// returned permanent are declared for the mechanisms that build them.
#[derive(Clone, Copy, Debug)]
pub enum KeywordEffect {
    /// "[Player] bolsters [count]" (CR 701.39a): the player chooses a creature they control
    /// with the least toughness among creatures they control, or tied for it, as the
    /// instruction resolves, and puts `count` +1/+1 counters on it. The choice is not a
    /// target. Sandsteppe Scavenger, Abzan Skycaptain, Dromoka's Gift.
    Bolster { player: Players, count: Amount },
    /// "Exile [cards] face down", which their owner may look at while they remain exiled
    /// (see CR 406.3), as foretell and Beseech the Mirror exile a card.
    ExileFaceDown(Objects),
    /// "If [permanents] would leave the battlefield, exile [them] instead of putting [them]
    /// anywhere else" (see CR 614.1a), as unearth and Whip of Erebos say.
    ExiledIfItLeaves(Objects),
}

impl KeywordEffect {
    /// Whether carrying it out may ask a player to choose ([`Effect::asks`]).
    pub const fn asks(&self) -> bool {
        match self {
            // Which of the creatures tied for the least toughness.
            KeywordEffect::Bolster { .. } => true,
            KeywordEffect::ExileFaceDown(_) | KeywordEffect::ExiledIfItLeaves(_) => false,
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
            KeywordEffect::ExileFaceDown(objects) | KeywordEffect::ExiledIfItLeaves(objects) => {
                Operands {
                    objects: Some(objects),
                    ..Operands::NONE
                }
            }
        }
    }

    /// Whether it may put a permanent onto the battlefield ([`Effect::enters_itself`]).
    pub const fn enters_itself(&self) -> bool {
        match self {
            KeywordEffect::Bolster { .. }
            | KeywordEffect::ExileFaceDown(_)
            | KeywordEffect::ExiledIfItLeaves(_) => false,
        }
    }

    /// Whether it may make a player draw a card ([`Effect::draws_itself`]).
    pub const fn draws_itself(&self) -> bool {
        match self {
            KeywordEffect::Bolster { .. }
            | KeywordEffect::ExileFaceDown(_)
            | KeywordEffect::ExiledIfItLeaves(_) => false,
        }
    }

    /// The player who carries it out, for rendering a clause about them.
    pub const fn subject(&self) -> Option<Players> {
        match self {
            KeywordEffect::Bolster { player, .. } => Some(*player),
            KeywordEffect::ExileFaceDown(_) | KeywordEffect::ExiledIfItLeaves(_) => None,
        }
    }

    /// What the definition check asks of the entry alone, apart from its operands
    /// ([`crate::Malformed`]). Bolster asks nothing more. Face-down exile and the exile
    /// replacement are refused until their mechanisms are built.
    pub const fn check(&self) -> Result<(), crate::Malformed> {
        match self {
            KeywordEffect::Bolster { .. } => Ok(()),
            KeywordEffect::ExileFaceDown(_) => {
                Err(crate::Malformed::NotYet("KeywordEffect::ExileFaceDown"))
            }
            KeywordEffect::ExiledIfItLeaves(_) => {
                Err(crate::Malformed::NotYet("KeywordEffect::ExiledIfItLeaves"))
            }
        }
    }

    /// The kind of counter it places on an object or player, if any.
    pub const fn placed_counter(&self) -> Option<CounterKind> {
        match self {
            KeywordEffect::Bolster { .. } => Some(CounterKind::PlusOne),
            KeywordEffect::ExileFaceDown(_) | KeywordEffect::ExiledIfItLeaves(_) => None,
        }
    }
}

// `Effect::Keyword` holds a reference, so adding it left `Effect` at its size.
const _: () = assert!(size_of::<Effect>() == 176);
