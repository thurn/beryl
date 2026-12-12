//! Walking an [`Effect`] tree and collecting the subtypes its instructions name.

use crate::characteristics::{BasicLandTypes, Subtypes};
use crate::continuous::Modification;
use crate::counter::CounterKind;
use crate::effect::{Branches, Effect};
use crate::words::Words;

use super::{Node, Visit};

impl Effect {
    /// The subtypes named in its modifications and text changes.
    #[allow(clippy::too_many_lines)]
    pub(super) fn subtypes(&self) -> Subtypes {
        let found = std::cell::RefCell::new(Subtypes::NONE);
        self.any(&|instruction| {
            let mut found = found.borrow_mut();
            match instruction {
                Effect::Modify { modifications, .. } => {
                    for given in modifications
                        .iter()
                        .filter_map(Modification::granted_subtypes)
                    {
                        *found = found.union(given);
                    }
                }
                Effect::Amass { army, .. } => {
                    *found = found
                        .with(crate::Subtype::Army)
                        .with(army.subtype.read(&Words::NONE));
                }
                Effect::ChangeText { words, .. } if words.land_types() => {
                    *found = (BasicLandTypes::ALL.subtypes()).fold(*found, Subtypes::with);
                }
                // A change of color words alone makes no subtype word read otherwise.
                Effect::ChangeText { .. }
                | Effect::Sequence(_)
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
                | Effect::ChooseAtRandom(_)
                | Effect::LookAt { .. }
                | Effect::ChooseValue { .. }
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
                | Effect::ReturnToBattlefield(_)
                | Effect::PutOntoBattlefield(_)
                | Effect::ReturnTransformed { .. }
                | Effect::Transform(_)
                | Effect::Meld(_)
                | Effect::Flip(_)
                | Effect::Reveal(_)
                | Effect::RevealUntil { .. }
                | Effect::PutIntoLibrary { .. }
                | Effect::PutBack { .. }
                | Effect::PutAnyOnBottom { .. }
                | Effect::Shuffle { .. }
                | Effect::ChangeSpeed { .. }
                | Effect::ShuffleInto { .. }
                | Effect::Dig { .. }
                | Effect::ExileUntil { .. }
                | Effect::Fateseal { .. }
                | Effect::Wish { .. }
                | Effect::Search { .. }
                | Effect::SearchZones { .. }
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
                | Effect::Keyword(_)
                | Effect::ManifestDread(_)
                | Effect::Subgame
                | Effect::FlipCoin(_)
                | Effect::DealDamage { .. }
                | Effect::PreventDamage { .. }
                | Effect::GainLife { .. }
                | Effect::LoseLife { .. }
                | Effect::CreateTokens { .. }
                | Effect::CreateTappedTokens { .. }
                | Effect::CreateSizedTokens(_)
                | Effect::CreateAttackingTokens { .. }
                | Effect::CreateCopies { .. }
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
                | Effect::RestartGame { .. }
                | Effect::CumulativeUpkeep
                | Effect::OnStack(_)
                | Effect::EndTurn
                | Effect::AdditionalStep(_)
                | Effect::AdditionalPhases { .. }
                | Effect::ExtraTurn(..) => {}
            }
            false
        });
        found.into_inner()
    }

    /// The kind of counter this instruction itself places on an object or player, if any.
    /// Exhaustive so every new [`Effect`] variant must be classified.
    #[allow(clippy::too_many_lines)]
    fn placed_counter(&self) -> Option<CounterKind> {
        match self {
            Effect::Keyword(keyword) => keyword.placed_counter(),
            Effect::AddCounters { kind, .. } | Effect::AddPlayerCounters { kind, .. } => {
                Some(*kind)
            }
            Effect::Earthbend { .. } | Effect::Monstrosity(_) | Effect::Adapt(_) => {
                Some(CounterKind::PlusOne)
            }
            Effect::PutOntoBattlefield(put) => put.counters.map(|(kind, _)| kind),
            // Doubling counters only adds counters of a kind already present; removing or paying
            // counters places none.
            Effect::DoubleCounters { .. }
            | Effect::RemoveCounters { .. }
            | Effect::RemoveAllCounters(_)
            | Effect::MayPayCounters { .. }
            | Effect::MayPayAnyCounters { .. }
            | Effect::MayPay { .. }
            | Effect::Sequence(_)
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
            | Effect::ChooseAtRandom(_)
            | Effect::LookAt { .. }
            | Effect::ChooseValue { .. }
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
            | Effect::ReturnToBattlefield(_)
            | Effect::ReturnTransformed { .. }
            | Effect::Transform(_)
            | Effect::Meld(_)
            | Effect::Flip(_)
            | Effect::Reveal(_)
            | Effect::RevealUntil { .. }
            | Effect::PutIntoLibrary { .. }
            | Effect::PutBack { .. }
            | Effect::PutAnyOnBottom { .. }
            | Effect::Shuffle { .. }
            | Effect::ChangeSpeed { .. }
            | Effect::ShuffleInto { .. }
            | Effect::Dig { .. }
            | Effect::ExileUntil { .. }
            | Effect::Fateseal { .. }
            | Effect::Wish { .. }
            | Effect::Search { .. }
            | Effect::SearchZones { .. }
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
            | Effect::Subgame
            | Effect::FlipCoin(_)
            | Effect::DealDamage { .. }
            | Effect::PreventDamage { .. }
            | Effect::GainLife { .. }
            | Effect::LoseLife { .. }
            | Effect::CreateTokens { .. }
            | Effect::CreateTappedTokens { .. }
            | Effect::CreateSizedTokens(_)
            | Effect::CreateAttackingTokens { .. }
            | Effect::CreateCopies { .. }
            | Effect::BecomeCopy { .. }
            | Effect::Mutate(_)
            | Effect::Amass { .. }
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
            | Effect::RestartGame { .. }
            | Effect::CumulativeUpkeep
            | Effect::OnStack(_)
            | Effect::EndTurn
            | Effect::AdditionalStep(_)
            | Effect::AdditionalPhases { .. }
            | Effect::ExtraTurn(..) => None,
        }
    }

    pub(super) fn walk(&self, visit: Visit) {
        if let Some(kind) = self.placed_counter() {
            visit(Node::PlacedCounter(kind));
        }
        let operands = self.operands();
        for players in [operands.players, operands.others].into_iter().flatten() {
            players.walk(visit);
        }
        for objects in [operands.objects, operands.to].into_iter().flatten() {
            objects.walk(visit);
        }
        for amount in [operands.amount, operands.size].into_iter().flatten() {
            amount.walk(visit);
        }
        if let Some(filter) = operands.filter {
            filter.walk(visit);
        }
        if let Some(condition) = operands.condition {
            condition.walk(visit);
        }
        match self.branches() {
            Branches::Sequence(effects) => {
                for effect in effects {
                    effect.walk(visit);
                }
            }
            Branches::If {
                condition,
                then,
                otherwise,
            } => {
                condition.walk(visit);
                then.walk(visit);
                if let Some(otherwise) = otherwise {
                    otherwise.walk(visit);
                }
            }
            Branches::Repeat {
                body,
                condition,
                action,
            } => {
                body.walk(visit);
                if let Some(condition) = condition {
                    condition.walk(visit);
                }
                if let Some(action) = action {
                    action.walk(visit);
                }
            }
            Branches::May(effect)
            | Branches::Unless(effect, _)
            | Branches::ForEachPlayer(effect)
            | Branches::ForEachObject(effect)
            | Branches::WhenFound(effect) => {
                effect.walk(visit);
            }
            Branches::Table(rows) => {
                for effect in rows.iter().flat_map(|row| row.effect) {
                    effect.walk(visit);
                }
            }
            Branches::Single => {
                if let Effect::Reflexive {
                    condition: Some(condition),
                    ..
                } = self
                {
                    condition.walk(visit);
                }
                for modification in self.modifications() {
                    modification.walk(visit);
                }
            }
        }
    }
}
