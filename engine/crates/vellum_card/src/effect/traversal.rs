//! Read an instruction and visit the instructions it can run.

use super::{Condition, Effect, Objects};
use crate::continuous::{Modification, RuleChange};
use crate::cost::Cost;

/// The instructions an effect can run, with the condition or cost that controls them.
pub(crate) enum Branches<'a> {
    Sequence(&'static [Effect]),
    If {
        condition: &'a Condition,
        then: &'static Effect,
        otherwise: Option<&'static Effect>,
    },
    May(&'static Effect),
    Unless(&'static Effect, &'a Cost),
    ForEachPlayer(&'static Effect),
    ForEachObject(&'static Effect),
    /// An [`Effect::Repeat`]'s body, with the condition that keeps it going if it has one.
    Repeat {
        body: &'static Effect,
        condition: Option<&'static Condition>,
        action: Option<&'static Effect>,
    },
    WhenFound(&'static Effect),
    /// A results table's rows ([`Effect::RollDie`]): the roll runs the one row its result
    /// falls in, each row's instructions in order.
    Table(&'static [super::DieResult]),
    Single,
}

impl Effect {
    /// How it reaches other instructions, if it contains any.
    #[inline]
    #[allow(
        clippy::too_many_lines,
        reason = "every effect is classified explicitly"
    )]
    pub(crate) const fn branches(&self) -> Branches<'_> {
        match self {
            Effect::Sequence(effects) => Branches::Sequence(effects),
            Effect::If {
                condition,
                then,
                otherwise,
            } => Branches::If {
                condition,
                then,
                otherwise: *otherwise,
            },
            Effect::May { effect, .. } => Branches::May(effect),
            Effect::Unless { effect, cost, .. } => Branches::Unless(effect, cost),
            Effect::ForEachPlayer { effect, .. } => Branches::ForEachPlayer(effect),
            Effect::ForEachObject { effect, .. } => Branches::ForEachObject(effect),
            Effect::Repeat { body, stop, .. } => Branches::Repeat {
                body,
                condition: stop.condition(),
                action: stop.action(),
            },
            Effect::ExileUntil { when_found, .. } => Branches::WhenFound(when_found),
            Effect::RollDie(crate::Roll { results, .. }) => Branches::Table(results),
            Effect::Choose { .. }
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
            | Effect::Amass { .. }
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
            | Effect::ExtraTurn(..) => Branches::Single,
        }
    }

    /// Whether any branch can suspend resolution to play a subgame.
    pub(crate) const fn starts_subgame(&self) -> bool {
        match self.branches() {
            Branches::Sequence(effects) => {
                let mut index = 0;
                while index < effects.len() {
                    if effects[index].starts_subgame() {
                        return true;
                    }
                    index += 1;
                }
                false
            }
            Branches::If {
                then, otherwise, ..
            } => {
                then.starts_subgame()
                    || match otherwise {
                        Some(effect) => effect.starts_subgame(),
                        None => false,
                    }
            }
            Branches::May(effect)
            | Branches::Unless(effect, _)
            | Branches::ForEachPlayer(effect)
            | Branches::ForEachObject(effect)
            | Branches::WhenFound(effect) => effect.starts_subgame(),
            Branches::Repeat { body, action, .. } => {
                body.starts_subgame()
                    || match action {
                        Some(action) => action.starts_subgame(),
                        None => false,
                    }
            }
            Branches::Table(rows) => {
                let mut row = 0;
                while row < rows.len() {
                    if Effect::Sequence(rows[row].effect).starts_subgame() {
                        return true;
                    }
                    row += 1;
                }
                false
            }
            Branches::Single => matches!(self, Effect::Subgame),
        }
    }

    /// The layer modifications this instruction starts.
    #[allow(clippy::too_many_lines)] // One exhaustive match, a line per instruction.
    pub const fn modifications(&self) -> &'static [Modification] {
        match *self {
            Effect::Modify { modifications, .. } => modifications,
            Effect::Earthbend { .. } => crate::ability::EARTHBEND_BECOMES,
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
            | Effect::Amass { .. }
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
            | Effect::ExtraTurn(..) => &[],
        }
    }

    /// Whether `test` holds of this instruction or of one inside it, whichever of them a
    /// resolution comes to.
    pub fn any(&self, test: &impl Fn(&Effect) -> bool) -> bool {
        self.any_instruction(&mut |instruction| test(instruction))
    }

    pub(crate) fn try_for_each_started_rule<E>(
        &self,
        mut visit: impl FnMut(&'static RuleChange) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut result = Ok(());
        self.any_instruction(&mut |instruction| {
            if let Some(rule) = instruction.started_rule() {
                result = visit(rule);
            }
            result.is_err()
        });
        result
    }

    fn any_instruction(&self, test: &mut impl FnMut(&Effect) -> bool) -> bool {
        if test(self) {
            return true;
        }
        match self.branches() {
            Branches::Sequence(effects) => {
                effects.iter().any(|effect| effect.any_instruction(test))
            }
            Branches::If {
                then, otherwise, ..
            } => {
                then.any_instruction(test)
                    || otherwise.is_some_and(|otherwise| otherwise.any_instruction(test))
            }
            Branches::May(effect)
            | Branches::Unless(effect, _)
            | Branches::ForEachPlayer(effect)
            | Branches::ForEachObject(effect)
            | Branches::WhenFound(effect) => effect.any_instruction(test),
            Branches::Repeat { body, action, .. } => {
                body.any_instruction(test)
                    || action.is_some_and(|action| action.any_instruction(test))
            }
            Branches::Table(rows) => rows
                .iter()
                .any(|row| row.effect.iter().any(|effect| effect.any_instruction(test))),
            Branches::Single => false,
        }
    }

    /// The objects its player must choose one of before it does anything else
    /// ([`Effect::Choose`], not optional): with none of them it does nothing at all, which a
    /// player about to pay for it can be told ([`crate::Ability::needs`]).
    pub const fn needs(&self) -> Option<Objects> {
        if let Branches::Sequence([first, ..]) = self.branches() {
            return first.needs();
        }
        match self.choice() {
            Some((among, false, _)) => Some(among),
            Some(_) | None => None,
        }
    }

    /// The mana its controller must pay for it to do anything: "you may pay [cost]. If you do,
    /// [the rest]", with nothing else in it ([`Effect::MayPay`] by [`crate::Players::You`],
    /// then only [`Effect::If`] on [`Condition::Did`] with no otherwise). A controller who
    /// can't pay is not asked, and the rest does nothing ([`crate::Ability::rests_on`]).
    pub const fn rests_on(&self) -> Option<crate::ManaCost> {
        let Branches::Sequence([first, rest @ ..]) = self.branches() else {
            return None;
        };
        let Effect::MayPay {
            player: crate::Players::You,
            cost,
        } = first
        else {
            return None;
        };
        let mut i = 0;
        while i < rest.len() {
            if !matches!(
                rest[i],
                Effect::If {
                    condition: Condition::Did,
                    otherwise: None,
                    ..
                }
            ) {
                return None;
            }
            i += 1;
        }
        Some(*cost)
    }

    /// The first rule change this starts as it resolves ([`Effect::ChangeRule`]).
    /// The ability caches it in [`crate::Ability::rule`].
    pub const fn starts(&self) -> Option<&'static RuleChange> {
        match self.branches() {
            Branches::Sequence(effects) => {
                let mut i = 0;
                while i < effects.len() {
                    if let Some(rule) = effects[i].starts() {
                        return Some(rule);
                    }
                    i += 1;
                }
                None
            }
            Branches::If {
                then, otherwise, ..
            } => match (then.starts(), otherwise) {
                (Some(rule), _) => Some(rule),
                (None, Some(otherwise)) => otherwise.starts(),
                (None, None) => None,
            },
            Branches::May(effect)
            | Branches::Unless(effect, _)
            | Branches::ForEachPlayer(effect)
            | Branches::ForEachObject(effect)
            | Branches::WhenFound(effect) => effect.starts(),
            Branches::Repeat { body, action, .. } => match body.starts() {
                Some(rule) => Some(rule),
                None => match action {
                    Some(action) => action.starts(),
                    None => None,
                },
            },
            Branches::Table(rows) => {
                let mut row = 0;
                while row < rows.len() {
                    if let Some(rule) = Effect::Sequence(rows[row].effect).starts() {
                        return Some(rule);
                    }
                    row += 1;
                }
                None
            }
            Branches::Single => self.started_rule(),
        }
    }

    /// The rule change this instruction itself starts.
    #[allow(clippy::too_many_lines)] // One exhaustive match, a line per instruction.
    pub(crate) const fn started_rule(&self) -> Option<&'static RuleChange> {
        match self {
            Effect::ChangeRule { rule, .. } => Some(rule),
            Effect::Goad(_) => Some(&crate::GOADED),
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
            | Effect::Amass { .. }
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
            | Effect::Modify { .. }
            | Effect::ChangeText { .. }
            | Effect::ExchangeControl(..)
            | Effect::Fight(..)
            | Effect::Attach { .. }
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

    /// The `part`-th [`Effect::ChangeMana`] instruction inside this effect in pre-order traversal.
    pub fn mana_change_at(&self, part: u8) -> Option<&'static crate::ManaChange> {
        let mut seen = 0u8;
        self.find_mana_change(&mut |change| {
            let found = seen == part;
            seen = seen.saturating_add(1);
            found.then_some(change)
        })
    }

    /// The pre-order index of `target` (by pointer identity) among the [`Effect::ChangeMana`]
    /// instructions inside this effect.
    pub fn mana_change_part(&self, target: &'static crate::ManaChange) -> Option<u8> {
        let mut seen = 0u8;
        self.find_mana_change(&mut |change| {
            let index = seen;
            seen = seen.saturating_add(1);
            core::ptr::eq(change, target).then_some(index)
        })
    }

    fn find_mana_change<T>(
        &self,
        visit: &mut impl FnMut(&'static crate::ManaChange) -> Option<T>,
    ) -> Option<T> {
        if let Effect::ChangeMana { change, .. } = *self
            && let Some(found) = visit(change)
        {
            return Some(found);
        }
        match self.branches() {
            Branches::Sequence(effects) => {
                for effect in effects {
                    if let Some(found) = effect.find_mana_change(visit) {
                        return Some(found);
                    }
                }
                None
            }
            Branches::If {
                then, otherwise, ..
            } => then
                .find_mana_change(visit)
                .or_else(|| otherwise.and_then(|e| e.find_mana_change(visit))),
            Branches::May(effect)
            | Branches::Unless(effect, _)
            | Branches::ForEachPlayer(effect)
            | Branches::ForEachObject(effect)
            | Branches::WhenFound(effect) => effect.find_mana_change(visit),
            Branches::Repeat { body, action, .. } => body
                .find_mana_change(visit)
                .or_else(|| action.and_then(|action| action.find_mana_change(visit))),
            Branches::Table(rows) => rows
                .iter()
                .flat_map(|row| row.effect)
                .find_map(|effect| effect.find_mana_change(visit)),
            Branches::Single => None,
        }
    }
}
