//! [`Effect::may_enter_permanent`]: whether carrying out an effect may put a permanent onto
//! the battlefield.

use super::{Effect, Found};
use crate::characteristics::Supertypes;
use crate::filter::Filter;

/// Whether `filter` requires the Basic supertype: a basic land never chooses as it enters
/// and is never an Aura.
fn requires_basic(filter: Filter) -> bool {
    match filter {
        Filter::Supertypes(s) => s.contains(Supertypes::BASIC),
        Filter::All(fs) => fs.iter().any(|&f| requires_basic(f)),
        Filter::Any
        | Filter::Types(_)
        | Filter::SubtypeWord(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Tapped
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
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
        | Filter::Unpaired
        | Filter::RingBearer(_)
        | Filter::FaceDown
        | Filter::Saddled
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::Not(_)
        | Filter::AnyOf(_)
        | Filter::InZone(_) => false,
    }
}

impl Effect {
    /// Whether carrying this out may put a permanent onto the battlefield attacking what the
    /// creature its cost returned was attacking ([`super::Attacking::WhatCostAttacked`]), as
    /// ninjutsu does (see [CR 702.49c]), so that paying the cost has to remember that.
    ///
    /// [CR 702.49c]: https://yawgatog.com/resources/magic-rules/#R70249c
    pub fn enters_attacking_what_cost_attacked(&self) -> bool {
        self.any(&|instruction| {
            matches!(
                instruction,
                Effect::PutOntoBattlefield(super::PutOnto {
                    attacking: Some(super::Attacking::WhatCostAttacked),
                    ..
                })
            )
        })
    }

    /// Whether carrying this out may put a permanent onto the battlefield, so that the
    /// permanent may have a choice to make as it enters, such as the Aura's of what it will
    /// enchant (see CR 303.4f). The resolving permanent spell is not counted: it is not an
    /// instruction of the effect. A sequence or a branch does when an instruction inside it
    /// does.
    pub fn may_enter_permanent(&self) -> bool {
        self.any(&Effect::enters_itself)
    }

    /// Whether this instruction, not one inside it, may put a permanent onto the battlefield.
    /// One that does so only later, as a delayed trigger does, does not: that resolves apart.
    #[allow(clippy::too_many_lines)] // One exhaustive match, a line per instruction.
    pub fn enters_itself(&self) -> bool {
        match *self {
            Effect::Keyword(keyword) => keyword.enters_itself(),
            Effect::ExileUntil { .. }
            | Effect::ReturnToBattlefield(_)
            | Effect::PutOntoBattlefield(_)
            | Effect::ReturnTransformed { .. }
            | Effect::Meld(_)
            | Effect::CreateCopies { .. }
            // A subgame or a restarted game plays out whatever its cards do.
            | Effect::Subgame
            | Effect::RestartGame { .. } => true,
            // A search puts what it finds onto the battlefield only when it says so, and a
            // basic land never chooses as it enters.
            Effect::Search { filter, found, .. } | Effect::SearchZones { filter, found, .. } => {
                matches!(found, Found::OntoBattlefield | Found::OntoBattlefieldTapped)
                    && !requires_basic(filter)
            }
            Effect::Sequence(_)
            | Effect::RollDie(crate::Roll { .. })
            | Effect::If { .. }
            | Effect::May { .. }
            | Effect::Unless { .. }
            | Effect::ForEachPlayer { .. }
            | Effect::ForEachObject { .. }
            | Effect::Repeat { .. }
            | Effect::Choose { .. }
            | Effect::ChooseCards { .. }
            | Effect::KeepByTypeSacrificeRest { .. }
            | Effect::SacrificeChosen { .. }
            | Effect::ChooseValue { .. }
            | Effect::ChooseAtRandom(_)
            | Effect::LookAt { .. }
            // A player takes the cards they dig for into their hand (`Taken`).
            | Effect::Dig { .. }
            | Effect::Counter(_)
            | Effect::CounterInto { .. }
            | Effect::CopySpell { .. }
            | Effect::Destroy { .. }
            | Effect::Regenerate(_)
            | Effect::Tap(_)
            | Effect::Untap(_)
            | Effect::SkipNextUntap(_)
            | Effect::Unattach(_)
            | Effect::PhaseOut(_)
            | Effect::Goad(_)
            | Effect::SetPrepared { .. }
            | Effect::Exile(_)
            | Effect::ExileUntilThisLeaves(_)
            | Effect::ExileLinked(_)
            | Effect::Sacrifice(_)
            | Effect::ReturnToHand(_)
            | Effect::PutIntoGraveyard(_)
            | Effect::Transform(_)
            | Effect::Flip(_)
            | Effect::Reveal(_)
            | Effect::RevealUntil { .. }
            | Effect::PutIntoLibrary { .. }
            | Effect::PutBack { .. }
            | Effect::PutAnyOnBottom { .. }
            | Effect::Shuffle { .. }
            | Effect::ChangeSpeed { .. }
            | Effect::ShuffleInto { .. }
            | Effect::Fateseal { .. }
            | Effect::Wish { .. }
            | Effect::Draw { .. }
            | Effect::Discard { .. }
            | Effect::DiscardCards(_)
            | Effect::DiscardUpTo { .. }
            | Effect::DiscardAtRandom { .. }
            | Effect::Mill { .. }
            | Effect::Manifest(_)
            | Effect::Scry { .. }
            | Effect::Surveil { .. }
            | Effect::Explore(_)
            | Effect::ManifestDread(_)
            | Effect::Amass { .. }
            | Effect::FlipCoin(_)
            | Effect::DealDamage { .. }
            | Effect::PreventDamage { .. }
            | Effect::GainLife { .. }
            | Effect::LoseLife { .. }
            | Effect::CreateTokens { .. }
            | Effect::CreateTappedTokens { .. }
            | Effect::CreateSizedTokens(_)
            | Effect::CreateAttackingTokens { .. }
            | Effect::BecomeCopy { .. }
            | Effect::Mutate(_)
            | Effect::AddCounters { .. }
            | Effect::Earthbend { .. }
            | Effect::AddPlayerCounters { .. }
            | Effect::MayPayCounters { .. }
            | Effect::MayPayAnyCounters { .. }
            | Effect::MayPay { .. }
            | Effect::RemoveCounters { .. }
            | Effect::RemoveAllCounters(_)
            | Effect::DoubleCounters { .. }
            | Effect::Monstrosity(_)
            | Effect::Adapt(_)
            | Effect::MarkAbilityUsed
            | Effect::ItBecomes(_)
            | Effect::Proliferate
            | Effect::AddMana { .. }
            | Effect::AddManaOfKind { .. }
            | Effect::AddManaInAnyCombination { .. }
            | Effect::AddManaOfOneColor { .. }
            | Effect::AddProduct { .. }
            | Effect::Modify { .. }
            | Effect::ChangeText { .. }
            | Effect::ExchangeControl(..)
            | Effect::Fight(..)
            | Effect::Attach { .. }
            | Effect::ChangeRule { .. }
            | Effect::ChangeMana { .. }
            | Effect::GainFlashback(_)
            | Effect::PermitCast { .. }
            | Effect::MayCast { .. }
            | Effect::UntapUpTo { .. }
            | Effect::Delay { .. }
            | Effect::GrantTrigger { .. }
            | Effect::Reflexive { .. }
            | Effect::GetEmblem { .. }
            | Effect::WinGame(_)
            | Effect::TakeDesignation { .. }
            | Effect::VentureIntoUndercity { .. }
            | Effect::Venture { .. }
            | Effect::RingTempts(_)
            | Effect::LoseGame(_)
            | Effect::ControlPlayer(_)
            | Effect::ExtraTurn(..)
            | Effect::AdditionalStep(_)
            | Effect::AdditionalPhases { .. }
            | Effect::CumulativeUpkeep
            | Effect::OnStack(_)
            | Effect::EndTurn => false,
        }
    }
}
