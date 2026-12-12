//! `Effect`: what a spell or ability does as it resolves, as data.
//!
//! An effect is a tree of instructions, each one the Comprehensive Rules define, over four
//! kinds of expression: which objects ([`Objects`]), which players ([`Players`]), how many
//! ([`Amount`]) and whether ([`Condition`]). Every node is `Copy` and built in `const`
//! context, with children behind `&'static` references, so a definition is a `static`.
//!
//! # Saying what the card says
//!
//! An entry is designed from its rule and says the card's words, not what they come to in a
//! two-player game: "each opponent" is [`Players::EachOpponent`] and "target
//! opponent" is [`Players::Target`], though both name the same player today. Which players a
//! target may be is its [`crate::TargetSpec`]'s to say, in the same words
//! ([`crate::Filter::Whose`]).
//!
//! # What the instruction before did
//!
//! Card text refers back to what it just did: "exile it", "that many", "if you do". Here
//! those are [`Objects::Those`], [`Amount::ThatMany`] and [`Condition::Did`], and each means
//! the outcome of the instruction before the one that reads it: the objects it acted on, as
//! they are now ([CR 400.7j](https://yawgatog.com/resources/magic-rules/#R4007j): "If an
//! effect causes an object to move to a public zone, other parts of that effect can find that
//! object"), how many or how much it did, and whether it did anything. The outcome of a
//! [`Effect::Sequence`] is its last instruction's; of an [`Effect::If`], [`Effect::May`] or
//! [`Effect::Unless`], what it ran, or nothing when it ran nothing; of an
//! [`Effect::ForEachPlayer`], every player's together. An [`Effect::DealDamage`] did
//! something only if it dealt damage to a player ("If a player is dealt damage this way"), not
//! when all its damage went to permanents or was prevented. The first instruction of a nested
//! effect reads what the enclosing one would. Nothing is named and nothing is looked up by
//! name: a reference is a value of its expression type.

mod amount;
mod asks;
pub mod build;
mod condition;
mod dice;
mod draws;
mod enters;
mod face_down;
mod instruction;
mod keyword;
mod operands;
mod reference;
mod runs;
mod stack;
mod takes;
mod terms;
mod traversal;

pub use amount::Amount;
pub use condition::{Comparison, Condition};
pub use dice::{DieResult, Roll, row, row_up};
pub use draws::Drawers;
pub use face_down::{FaceDownWay, Manifest};
pub use instruction::Effect;
pub use keyword::KeywordEffect;
pub use operands::Operands;
pub use reference::{Objects, Players, Recipients};
pub use stack::{StackEffect, TargetChange};
pub use terms::{
    Attacking, CastFace, CastTerms, CopyChange, CopyException, ExileMatch, Found, LibraryOrder,
    LibraryPosition, LibraryRest, PermitStatus, PreventSide, Prevention, PutOnto, Regeneration,
    SizedTokens, Stop, Taken, TimeOfDay,
};
pub(crate) use traversal::Branches;

impl Effect {
    /// No instruction: what an ability that never resolves does, such as a static ability.
    pub const NOTHING: Effect = Effect::Sequence(&[]);
}
