//! [`Effect::drawers`]: which players carrying out an effect may make draw a card.

use super::{Effect, Players};

/// Which players carrying out an effect may make draw a card, so that a card with miracle may
/// be revealed as it is drawn (see CR 702.94a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawers {
    /// No player draws.
    Nobody,
    /// Only the effect's controller draws ("you draw").
    Controller,
    /// Any player may draw.
    Anyone,
}

impl Drawers {
    /// The players either of two effects may make draw.
    #[must_use]
    pub const fn or(self, other: Drawers) -> Drawers {
        match (self, other) {
            (Drawers::Anyone, _) | (_, Drawers::Anyone) => Drawers::Anyone,
            (Drawers::Controller, _) | (_, Drawers::Controller) => Drawers::Controller,
            (Drawers::Nobody, Drawers::Nobody) => Drawers::Nobody,
        }
    }
}

impl Effect {
    /// Which players carrying this out may make draw a card. A sequence or a branch may make
    /// a player draw when an instruction inside it does.
    pub fn drawers(&self) -> Drawers {
        let found = core::cell::Cell::new(Drawers::Nobody);
        self.any(&|effect| {
            let yours = matches!(
                effect,
                Effect::Draw {
                    player: Players::You,
                    ..
                }
            );
            let drawers = if yours {
                Drawers::Controller
            } else if effect.draws_itself() {
                Drawers::Anyone
            } else {
                Drawers::Nobody
            };
            found.set(found.get().or(drawers));
            found.get() == Drawers::Anyone
        });
        found.get()
    }

    /// Whether this instruction, not one inside it, may make a player draw a card. One that
    /// does so only later, as a delayed or reflexive trigger, or a room of a dungeon does, does
    /// not: that resolves apart. Putting a card into a hand other than by drawing it, as a dig
    /// or a search does, is no draw.
    #[allow(clippy::too_many_lines)] // One exhaustive match, a line per instruction.
    pub fn draws_itself(&self) -> bool {
        match *self {
            Effect::Keyword(keyword) => keyword.draws_itself(),
            Effect::Draw { .. }
            // A subgame or a restarted game plays out whatever its cards do.
            | Effect::Subgame
            | Effect::RestartGame { .. } => true,
            Effect::AddCounters { .. }
            | Effect::Earthbend { .. }
            | Effect::MarkAbilityUsed
            | Effect::ItBecomes(_)
            | Effect::Proliferate
            | Effect::AddMana { .. }
            | Effect::AddManaInAnyCombination { .. }
            | Effect::AddManaOfOneColor { .. }
            | Effect::AddManaOfKind { .. }
            | Effect::AddPlayerCounters { .. }
            | Effect::AddProduct { .. }
            | Effect::AdditionalPhases { .. }
            | Effect::AdditionalStep(_)
            | Effect::Amass { .. }
            | Effect::Attach { .. }
            | Effect::BecomeCopy { .. }
            | Effect::ChangeMana { .. }
            | Effect::ChangeRule { .. }
            | Effect::ChangeText { .. }
            | Effect::Choose { .. }
            | Effect::ChooseAtRandom(_)
            | Effect::ChooseCards { .. }
            | Effect::ChooseValue { .. }
            | Effect::ControlPlayer(_)
            | Effect::CopySpell { .. }
            | Effect::Counter(_)
            | Effect::CounterInto { .. }
            | Effect::CreateAttackingTokens { .. }
            | Effect::CreateCopies { .. }
            | Effect::CreateTokens { .. }
            | Effect::CreateTappedTokens { .. }
            | Effect::CreateSizedTokens(_)
            | Effect::CumulativeUpkeep
            | Effect::OnStack(_)
            | Effect::DealDamage { .. }
            | Effect::Delay { .. }
            | Effect::Destroy { .. }
            | Effect::Dig { .. }
            | Effect::Discard { .. }
            | Effect::DiscardAtRandom { .. }
            | Effect::DiscardCards(_)
            | Effect::DiscardUpTo { .. }
            | Effect::DoubleCounters { .. }
            | Effect::Monstrosity(_)
            | Effect::Adapt(_)
            | Effect::EndTurn
            | Effect::ExchangeControl(..)
            | Effect::Fight(..)
            | Effect::Exile(_)
            | Effect::ExileLinked(_)
            | Effect::ExileUntil { .. }
            | Effect::ExileUntilThisLeaves(_)
            | Effect::Explore(_)
            | Effect::ExtraTurn(..)
            | Effect::Fateseal { .. }
            | Effect::Flip(_)
            | Effect::FlipCoin(_)
            | Effect::ForEachObject { .. }
            | Effect::ForEachPlayer { .. }
            | Effect::GainFlashback(_)
            | Effect::GainLife { .. }
            | Effect::GetEmblem { .. }
            | Effect::Goad(_)
            | Effect::GrantTrigger { .. }
            | Effect::If { .. }
            | Effect::LookAt { .. }
            | Effect::LoseGame(_)
            | Effect::LoseLife { .. }
            | Effect::ManifestDread(_)
            | Effect::May { .. }
            | Effect::MayCast { .. }
            | Effect::MayPayCounters { .. }
            | Effect::MayPayAnyCounters { .. }
            | Effect::MayPay { .. }
            | Effect::Meld(_)
            | Effect::Mill { .. }
            | Effect::Manifest(_)
            | Effect::Modify { .. }
            | Effect::Mutate(_)
            | Effect::PermitCast { .. }
            | Effect::PhaseOut(_)
            | Effect::PreventDamage { .. }
            | Effect::PutAnyOnBottom { .. }
            | Effect::PutBack { .. }
            | Effect::PutIntoGraveyard(_)
            | Effect::PutIntoLibrary { .. }
            | Effect::PutOntoBattlefield(_)
            | Effect::Reflexive { .. }
            | Effect::Regenerate(_)
            | Effect::RemoveAllCounters(_)
            | Effect::RemoveCounters { .. }
            | Effect::Repeat { .. }
            | Effect::ReturnToBattlefield(_)
            | Effect::ReturnToHand(_)
            | Effect::ReturnTransformed { .. }
            | Effect::Reveal(_)
            | Effect::RevealUntil { .. }
            | Effect::Sacrifice(_)
            | Effect::KeepByTypeSacrificeRest { .. }
            | Effect::SacrificeChosen { .. }
            | Effect::Scry { .. }
            | Effect::Search { .. }
            | Effect::SearchZones { .. }
            | Effect::Sequence(_)
            | Effect::RollDie(crate::Roll { .. })
            | Effect::SetPrepared { .. }
            | Effect::Shuffle { .. }
            | Effect::ChangeSpeed { .. }
            | Effect::ShuffleInto { .. }
            | Effect::Surveil { .. }
            | Effect::TakeDesignation { .. }
            | Effect::Tap(_)
            | Effect::SkipNextUntap(_)
            | Effect::Unattach(_)
            | Effect::Transform(_)
            | Effect::Unless { .. }
            | Effect::Untap(_)
            | Effect::UntapUpTo { .. }
            | Effect::VentureIntoUndercity { .. }
            | Effect::Venture { .. }
            | Effect::RingTempts(_)
            | Effect::WinGame(_)
            | Effect::Wish { .. } => false,
        }
    }
}
