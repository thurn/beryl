//! Triggers on what a player does: commits a crime, casts or copies a spell, sacrifices a
//! permanent, cycles a card.

use super::{Subject, Trigger, TriggerEvent};
use crate::effect::Players;
use crate::filter::Filter;

impl Trigger {
    /// "Whenever [whose] cast or copy a spell" that `spell` accepts
    /// ([`TriggerEvent::CastsOrCopies`]).
    pub const fn casts_or_copies(whose: Players, spell: Filter) -> Trigger {
        Trigger::of(TriggerEvent::CastsOrCopies, Subject::A(spell)).whose(whose)
    }

    /// "Whenever [whose] commit a crime" ([`TriggerEvent::CommitsCrime`]).
    pub const fn commits_crime(whose: Players) -> Trigger {
        Trigger::of(TriggerEvent::CommitsCrime, Subject::A(Filter::Any)).whose(whose)
    }

    /// "Whenever you commit a crime": Blood Hustler, Magda, the Hoardmaster.
    pub const YOU_COMMIT_A_CRIME: Trigger = Trigger::commits_crime(Players::You);

    /// "Whenever [whose] sacrifice [subject]" ([`TriggerEvent::Sacrifices`]).
    pub const fn sacrifices(whose: Players, subject: Subject) -> Trigger {
        Trigger::of(TriggerEvent::Sacrifices, subject).whose(whose)
    }

    /// "When you cycle this card" ([`TriggerEvent::Cycles`]): the cycler is its owner, who
    /// had it in hand.
    pub const CYCLED: Trigger = Trigger::cycles(Players::You, Subject::This);

    /// "Whenever [whose] cycle [subject]" ([`TriggerEvent::Cycles`]): Lightning Rift's
    /// "Whenever a player cycles a card". "Whenever you cycle or discard a card" (Drake
    /// Haven) is the discard trigger, which already sees the cycling discard once.
    pub const fn cycles(whose: Players, subject: Subject) -> Trigger {
        Trigger::of(TriggerEvent::Cycles, subject).whose(whose)
    }
}
