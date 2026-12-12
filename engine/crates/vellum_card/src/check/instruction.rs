//! Checks that apply to one instruction and the operands it reads.

use super::{Checked, Malformed, Scope, both};
use crate::PutOnto;
use crate::ability::AbilityKind;
use crate::continuous::Duration;
use crate::effect::{Amount, Effect, Objects, Operands, Players, Recipients};
use crate::ids::Zone;
use crate::prompt::Shape;

/// Whether `effect` needs its ability's source object (`Resolution::needed_source` in
/// `vellum_rules`), so a dungeon room, an emblem's ability or a designation's ability cannot
/// use it ([`Malformed::NeedsSource`]).
const fn needs_source(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::DealDamage { .. }
            | Effect::MarkAbilityUsed
            | Effect::FlipCoin(_)
            | Effect::ExileLinked(_)
            | Effect::ExileUntilThisLeaves(_)
            | Effect::Mutate(_)
            | Effect::PutOntoBattlefield(
                PutOnto {
                    attacking: Some(_),
                    ..
                } | PutOnto { linked: true, .. }
            )
    )
}

/// Whether a results table covers each result of a `sides`-sided die once, its rows in
/// order ([`Malformed::DieTable`]). An empty table reads the result later, so it passes.
const fn die_table(sides: u8, results: &[crate::DieResult]) -> Result<(), Malformed> {
    if sides == 0 {
        return Err(Malformed::DieTable);
    }
    if results.is_empty() {
        return Ok(());
    }
    let mut next = 1;
    let mut i = 0;
    while i < results.len() {
        let row = results[i];
        if row.low != next || row.high < row.low || (row.high > sides && row.high != u8::MAX) {
            return Err(Malformed::DieTable);
        }
        // Nothing follows a row with no upper end.
        if row.high == u8::MAX && i + 1 < results.len() {
            return Err(Malformed::DieTable);
        }
        next = row.high.wrapping_add(1);
        i += 1;
    }
    if results[results.len() - 1].high >= sides {
        Ok(())
    } else {
        Err(Malformed::DieTable)
    }
}

/// Whether `ability` is ward with a cost its effect can ask for ([`Malformed::WardCost`]).
const fn ward_cost_ok(ability: &crate::Ability) -> bool {
    use crate::cost::{Chosen, CostAction, CostPart, Measure};
    let is_ward = matches!(
        ability.trigger(),
        Some(crate::Trigger {
            event: crate::TriggerEvent::BecomesTargetOfSpellOrAbility,
            ..
        })
    );
    let cost = ability.cost();
    let no_mana = super::no_mana(cost);
    is_ward
        && cost.mana.x == 0
        && match cost.parts() {
            [] => !no_mana,
            [CostPart::Life(n)] => *n > 0,
            [
                CostPart::Chosen(
                    CostAction::Discard,
                    Chosen {
                        zone: Zone::Hand,
                        other: false,
                        measure: Measure::Count(1),
                        ..
                    },
                ),
            ] => no_mana,
            [
                CostPart::Chosen(
                    CostAction::Sacrifice,
                    Chosen {
                        zone: Zone::Battlefield,
                        other: false,
                        measure: Measure::Count(n),
                        ..
                    },
                ),
            ] => no_mana && *n > 0,
            _ => false,
        }
}

/// Whether a [`crate::StackEffect::ChangeTargets`] of `of` changes what `ability` targets on
/// the stack, as [`Malformed::ChangeTargets`] says: `of` is a target spell or ability, and
/// "change the target" is said only of one with a single target, which has one target to
/// change (see CR 115.7a).
const fn change_targets_ok(
    ability: &crate::Ability,
    of: &Objects,
    how: &crate::TargetChange,
) -> bool {
    let Objects::Target(n) = of else {
        return false;
    };
    let targets = ability.targets();
    if n.index() >= targets.len() {
        return false;
    }
    let spec = targets[n.index()];
    let on_stack = spec.kind.spells() || spec.kind.abilities().is_some();
    on_stack
        && match how {
            crate::TargetChange::ChangeTheTarget => spec.single_target,
            crate::TargetChange::ChooseNew | crate::TargetChange::ChangeOneTo(_) => true,
        }
}

impl Scope<'_> {
    /// One instruction without those it holds: what the check asks of its entry alone, and
    /// of each of its operands.
    #[allow(clippy::too_many_lines)] // Each instruction is classified in one match.
    pub(super) const fn instruction(self, effect: &Effect) -> Checked {
        let source = if !self.has_source && needs_source(effect) {
            Err(Malformed::NeedsSource)
        } else {
            Ok(())
        };
        let entry = match effect {
            Effect::Keyword(keyword) => keyword.check(),
            Effect::CreateSizedTokens(sized) => sized_token(sized.token),
            Effect::OnStack(crate::StackEffect::Ward) => {
                if ward_cost_ok(self.ability) {
                    Ok(())
                } else {
                    Err(Malformed::WardCost)
                }
            }
            Effect::OnStack(crate::StackEffect::ChangeTargets { of, how }) => {
                if change_targets_ok(self.ability, of, how) {
                    Ok(())
                } else {
                    Err(Malformed::ChangeTargets)
                }
            }
            // "Until you lose control of" or "until it becomes unattached" one object: a rule of
            // the game or a mana change has no object whose controller or attachment it follows.
            Effect::ChangeRule {
                duration: Duration::WhileControlled | Duration::WhileAttached,
                ..
            }
            | Effect::ChangeMana {
                duration: Duration::WhileControlled | Duration::WhileAttached,
                ..
            }
            | Effect::PermitCast {
                duration: Duration::WhileControlled | Duration::WhileAttached,
                ..
            } => Err(Malformed::WhileControlled),
            Effect::ChangeRule { rule, .. } => self.rule(rule),
            Effect::DealDamage {
                to: Recipients::Divided { spec, total },
                amount,
            } => {
                let targets = self.ability.targets();
                if spec.index() < targets.len()
                    && *total > 0
                    && matches!(amount, Amount::Fixed(n) if *n == *total)
                    && targets[spec.index()].required() <= 1
                    && targets[spec.index()].count == *total
                    && matches!(
                        targets[spec.index()].kind,
                        crate::TargetKind::Permanent
                            | crate::TargetKind::Player
                            | crate::TargetKind::PermanentOrPlayer
                    )
                {
                    Ok(())
                } else {
                    Err(Malformed::Target)
                }
            }
            Effect::PreventDamage {
                to: Recipients::Divided { .. },
                ..
            } => Err(Malformed::Target),
            Effect::PreventDamage { to, side, .. }
                if !matches!(side, crate::PreventSide::To)
                    && !matches!(to, Recipients::Permanents(_)) =>
            {
                Err(Malformed::Target)
            }
            Effect::CounterInto { zone, .. } => match zone {
                Zone::Exile | Zone::Library => Ok(()),
                Zone::Hand
                | Zone::Battlefield
                | Zone::Graveyard
                | Zone::Stack
                | Zone::Nowhere
                | Zone::Merged
                | Zone::Command => Err(Malformed::Countered),
            },
            Effect::CreateCopies {
                except: Some(ix), ..
            }
            | Effect::BecomeCopy {
                except: Some(ix), ..
            }
            | Effect::CopySpell {
                except: Some(ix), ..
            } if ix.index() >= self.face.excepts.len() => Err(Malformed::Copy),
            Effect::AddMana { .. } | Effect::AddProduct { .. }
                if !matches!(self.ability.kind(), AbilityKind::Mana) =>
            {
                Err(Malformed::AddMana)
            }
            Effect::RestartGame { .. } | Effect::Subgame
                if matches!(
                    self.ability.kind(),
                    AbilityKind::Replacement | AbilityKind::Mana
                ) =>
            {
                Err(Malformed::NewGame)
            }
            Effect::EndTurn if matches!(self.ability.kind(), AbilityKind::Replacement) => {
                Err(Malformed::EndTurn)
            }
            // Its cost is the ability's, paid for each age counter: mana alone or life alone.
            Effect::CumulativeUpkeep => {
                let cost = self.ability.cost();
                match cost.parts() {
                    [] => Ok(()),
                    [crate::CostPart::Life(n)] if *n > 0 && super::no_mana(cost) => Ok(()),
                    _ => Err(Malformed::Cost),
                }
            }
            Effect::Modify {
                objects,
                modifications,
                ..
            } => self.resolved_modifications(objects, modifications),
            // One object, picked: the one run of picks the interpreter asks.
            Effect::Choose { prompt, .. }
                if !(matches!(prompt.purpose.shape(), Shape::Pick) && prompt.most == 1) =>
            {
                Err(Malformed::Chosen)
            }
            Effect::Choose {
                hidden: true,
                optional,
                among,
                ..
            } if !*optional
                || !matches!(
                    among,
                    Objects::InZoneOf {
                        zone: Zone::Hand | Zone::Library,
                        ..
                    }
                ) =>
            {
                Err(Malformed::Chosen)
            }
            // Several objects, picked one at a time: the run of picks the interpreter asks.
            Effect::ChooseCards { prompt, .. }
                if !matches!(prompt.purpose.shape(), Shape::Pick) =>
            {
                Err(Malformed::Chosen)
            }
            Effect::MayCast {
                player: Players::EachPlayer | Players::EachOpponent | Players::EachOther(_),
                ..
            } => Err(Malformed::CastPlayer),
            Effect::ExileUntil {
                player: Players::EachPlayer | Players::EachOpponent | Players::EachOther(_),
                ..
            }
            | Effect::RevealUntil {
                player: Players::EachPlayer | Players::EachOpponent | Players::EachOther(_),
                ..
            } => Err(Malformed::ExilePlayer),
            Effect::ExileUntil {
                matching: crate::ExileMatch::SharesTypeWithTriggeringSpell,
                ..
            } if !matches!(self.ability.trigger(), Some(trigger) if trigger.event.is_cast()) => {
                Err(Malformed::TriggeredOn)
            }
            Effect::MayCast {
                free: false,
                free_below: Some(_),
                ..
            } => Err(Malformed::CastLimit),
            Effect::PermitCast {
                duration: Duration::UntilYourNextTurn,
                ..
            } => Err(Malformed::Permitted),
            Effect::PutOntoBattlefield(PutOnto {
                under: Some(Players::EachPlayer | Players::EachOpponent | Players::EachOther(_)),
                ..
            })
            | Effect::ReturnTransformed {
                under: Some(Players::EachPlayer | Players::EachOpponent | Players::EachOther(_)),
                ..
            } => Err(Malformed::Under),
            Effect::Fateseal { count, .. } => match count {
                Amount::Fixed(1) => Ok(()),
                Amount::Fixed(_)
                | Amount::X
                | Amount::ThatMany
                | Amount::Carried
                | Amount::ThoseOf(_)
                | Amount::Count(_)
                | Amount::Times(..)
                | Amount::DividedBy { .. }
                | Amount::Half { .. }
                | Amount::Plus(..)
                | Amount::CardTypesAmong(_)
                | Amount::DifferentPowers(_)
                | Amount::Party(_)
                | Amount::Power(_)
                | Amount::Toughness(_)
                | Amount::Devoured(_)
                | Amount::ManaValue(_)
                | Amount::Counters(..)
                | Amount::PlayerCounters(..)
                | Amount::Life(_)
                | Amount::Most(..)
                | Amount::Fewest(..)
                | Amount::PlayersWho(..)
                | Amount::Devotion { .. }
                | Amount::If { .. }
                | Amount::SpellsCast(_)
                | Amount::SpellsCastThisGame(_)
                | Amount::Speed(_)
                | Amount::CardsDrawn(_)
                | Amount::SpellsCastBefore
                | Amount::TimesReplicated
                | Amount::TimesKicked
                | Amount::ColorsSpent
                | Amount::ManaSpent(_) => Err(Malformed::Fateseal),
            },
            Effect::Delay {
                ability, object, ..
            } => {
                let abilities = self.face.abilities;
                let delayed = ability.index() < abilities.len()
                    && match abilities[ability.index()].trigger() {
                        Some(trigger) => {
                            trigger.delayed
                                && !trigger.exact_turn
                                && trigger.until.is_none()
                                && !matches!(trigger.event, crate::TriggerEvent::Reflexive)
                        }
                        None => false,
                    }
                    && !matches!(
                        object,
                        Some(
                            Objects::All { .. }
                                | Objects::InZoneOf { .. }
                                | Objects::CardsIn { .. }
                                | Objects::ExiledWithThis
                                | Objects::Pair
                                | Objects::LibraryTop { .. }
                                | Objects::Matching(..)
                                | Objects::ExceptThose(_)
                        )
                    );
                if delayed {
                    Ok(())
                } else {
                    Err(Malformed::Delayed)
                }
            }
            // A delayed ability with a duration is one of the face's own, written with
            // `Trigger::until`.
            Effect::GrantTrigger { ability } => {
                let abilities = self.face.abilities;
                let granted = ability.index() < abilities.len()
                    && matches!(
                        abilities[ability.index()].trigger(),
                        Some(t) if t.delayed
                            && t.until.is_some()
                            && !matches!(t.until, Some(Duration::WhileAttached))
                    );
                if granted {
                    Ok(())
                } else {
                    Err(Malformed::Delayed)
                }
            }
            // A reflexive ability is one of the face's own, written with `Trigger::REFLEXIVE`.
            Effect::Reflexive {
                condition,
                ability,
                carrying,
            } => {
                let abilities = self.face.abilities;
                let reflexive = ability.index() < abilities.len()
                    && matches!(
                        abilities[ability.index()].trigger(),
                        Some(t) if t.delayed && matches!(t.event, crate::TriggerEvent::Reflexive)
                    );
                if !reflexive {
                    Err(Malformed::Delayed)
                } else if let Some(condition) = condition
                    && let Err(malformed) = self.condition(condition)
                {
                    Err(malformed)
                } else if let Some(carrying) = carrying {
                    self.amount(carrying)
                } else {
                    Ok(())
                }
            }
            Effect::ExtraTurn(_, Some(ability)) => {
                let abilities = self.face.abilities;
                if ability.index() < abilities.len()
                    && matches!(abilities[ability.index()].trigger(), Some(t) if t.delayed && t.exact_turn && matches!(t.event, crate::TriggerEvent::Step(_)))
                {
                    Ok(())
                } else {
                    Err(Malformed::Delayed)
                }
            }
            Effect::GetEmblem { emblem, .. } => super::check_emblem(emblem),
            Effect::RollDie(crate::Roll { sides, results, .. }) => die_table(*sides, results),
            Effect::Sequence(_)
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
            | Effect::Amass { .. }
            | Effect::Subgame
            | Effect::FlipCoin(_)
            | Effect::DealDamage { .. }
            | Effect::PreventDamage { .. }
            | Effect::GainLife { .. }
            | Effect::LoseLife { .. }
            | Effect::CreateTokens { .. }
            | Effect::CreateTappedTokens { .. }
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
            | Effect::ChangeText { .. }
            | Effect::ExchangeControl(..)
            | Effect::Fight(..)
            | Effect::Attach { .. }
            | Effect::ChangeMana { .. }
            | Effect::GainFlashback(_)
            | Effect::PermitCast { .. }
            | Effect::MayCast { .. }
            | Effect::UntapUpTo { .. }
            | Effect::WinGame(_)
            | Effect::TakeDesignation { .. }
            | Effect::VentureIntoUndercity { .. }
            | Effect::Venture { .. }
            | Effect::RingTempts(_)
            | Effect::LoseGame(_)
            | Effect::ControlPlayer(_)
            | Effect::RestartGame { .. }
            | Effect::EndTurn
            | Effect::AdditionalStep(_)
            | Effect::AdditionalPhases { .. }
            | Effect::ExtraTurn(_, None) => Ok(()),
        };
        both(source, both(entry, self.operands(effect.operands())))
    }

    const fn operands(self, operands: Operands) -> Checked {
        let players = match operands.players {
            Some(players) => self.players(players),
            None => Ok(()),
        };
        let others = match operands.others {
            Some(players) => self.players(players),
            None => Ok(()),
        };
        let objects = match operands.objects {
            Some(objects) => self.objects(objects),
            None => Ok(()),
        };
        let to = match operands.to {
            Some(objects) => self.objects(objects),
            None => Ok(()),
        };
        let amount = match operands.amount {
            Some(amount) => self.amount(amount),
            None => Ok(()),
        };
        let size = match operands.size {
            Some(amount) => self.amount(amount),
            None => Ok(()),
        };
        let filter = match operands.filter {
            Some(filter) => self.filter(filter),
            None => Ok(()),
        };
        let condition = match operands.condition {
            Some(condition) => self.condition(condition),
            None => Ok(()),
        };
        both(
            both(players, others),
            both(
                both(objects, to),
                both(both(both(amount, size), filter), condition),
            ),
        )
    }
}

/// Whether `token` can be created X/X ([`Effect::CreateSizedTokens`]): one face with
/// [`crate::Ability::sized_by_x`].
const fn sized_token(token: &crate::CardDef) -> Checked {
    let [face] = token.faces else {
        return Err(Malformed::SizedToken);
    };
    let mut i = 0;
    while i < face.abilities.len() {
        if face.abilities[i].is_sized_by_x() {
            return Ok(());
        }
        i += 1;
    }
    Err(Malformed::SizedToken)
}
