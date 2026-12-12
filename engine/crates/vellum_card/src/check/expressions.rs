//! Validate player and amount expressions against the ability that uses them.

use crate::effect::{Amount, Objects, Players};
use crate::target::TargetKind;
use crate::trigger::{Subject, Trigger, TriggerEvent};

use super::{Checked, Malformed, Scope, both};

impl Scope<'_> {
    pub(super) const fn players(self, players: &Players) -> Checked {
        match players {
            Players::You
            | Players::EachOpponent
            | Players::EachPlayer
            | Players::Enchanted
            | Players::SubgameNonwinners
            | Players::GiftRecipient => Ok(()),
            Players::Target(target) => match self.target(*target) {
                Some(TargetKind::Player | TargetKind::PermanentOrPlayer) => Ok(()),
                Some(
                    TargetKind::Permanent
                    | TargetKind::Spell
                    | TargetKind::SpellOrPermanent
                    | TargetKind::GraveyardCard
                    | TargetKind::Ability
                    | TargetKind::ActivatedAbility
                    | TargetKind::TriggeredAbility
                    | TargetKind::SpellOrTriggeredAbility
                    | TargetKind::SpellOrAbility,
                )
                | None => Err(Malformed::Target),
            },
            Players::ControllerOf(objects) | Players::OwnerOf(objects) => {
                both(self.kept(objects), self.objects(objects))
            }
            Players::EachOther(players) => self.players(players),
            Players::ThatPlayer if self.for_a_player => Ok(()),
            Players::ThatPlayer => match self.ability.trigger() {
                Some(trigger) if trigger.event.names_a_player() => Ok(()),
                _ => Err(Malformed::ThatPlayer),
            },
            Players::DefendingPlayer => match self.ability.trigger() {
                Some(trigger) if trigger.records_defending_player() => Ok(()),
                _ => Err(Malformed::DefendingPlayer),
            },
        }
    }

    /// "Enters with a counter on it for each time it was kicked" counts the payments of the
    /// face's multikicker cost, so it needs one.
    pub(super) const fn kicked_counters(self) -> Checked {
        if self.face.multikicked() {
            Ok(())
        } else {
            Err(Malformed::EntersWith)
        }
    }

    /// Madness's discard ([`crate::Ability::madness`]) works in the hand, and its face lists
    /// the madness cost the card is cast for ([`crate::CastingOption::Madness`]), which
    /// supplies the cast.
    pub(super) const fn madness(self) -> Checked {
        if !self.ability.zones().contains(crate::Zone::Hand) {
            return Err(Malformed::Paid);
        }
        let mut i = 0;
        while i < self.face.casting.len() {
            if matches!(self.face.casting[i], crate::CastingOption::Madness(_)) {
                return Ok(());
            }
            i += 1;
        }
        Err(Malformed::Paid)
    }

    pub(super) const fn amount(self, amount: &Amount) -> Checked {
        match amount {
            // Only a permanent's own memo says what it devoured.
            Amount::Fixed(_)
            | Amount::X
            | Amount::ThatMany
            | Amount::ColorsSpent
            | Amount::Devoured(Objects::This) => Ok(()),
            // "For each time it was kicked" counts the payments of the face's multikicker cost.
            Amount::TimesKicked if self.face.multikicked() => Ok(()),
            Amount::TimesKicked => Err(Malformed::Paid),
            Amount::Devoured(_) => Err(Malformed::NotYet("Amount::Devoured of another object")),
            Amount::Carried => match self.ability.trigger() {
                Some(trigger) if trigger.delayed => Ok(()),
                Some(Trigger {
                    event:
                        TriggerEvent::DealsDamage
                        | TriggerEvent::DealsDamageToPlayer
                        | TriggerEvent::IsDealtDamage { .. }
                        | TriggerEvent::GainsLife
                        | TriggerEvent::LosesLife,
                    ..
                }) => Ok(()),
                _ => Err(Malformed::Carried),
            },
            Amount::SpellsCastBefore | Amount::TimesReplicated => match self.ability.trigger() {
                Some(Trigger {
                    event: TriggerEvent::Casts,
                    subject: Subject::This,
                    ..
                }) => Ok(()),
                _ => Err(Malformed::CastBefore),
            },
            Amount::Count(objects)
            | Amount::CardTypesAmong(objects)
            | Amount::DifferentPowers(objects) => self.objects(objects),
            Amount::DividedBy { by: 0, .. } => Err(Malformed::ZeroDivisor),
            Amount::DividedBy { of: amount, .. }
            | Amount::Times(_, amount)
            | Amount::Plus(_, amount)
            | Amount::Half { of: amount, .. } => self.amount(amount),
            Amount::Life(players)
            | Amount::Devotion { players, .. }
            | Amount::PlayerCounters(players, _)
            | Amount::ThoseOf(players)
            | Amount::SpellsCast(players)
            | Amount::SpellsCastThisGame(players)
            | Amount::Speed(players)
            | Amount::CardsDrawn(players)
            | Amount::Party(players) => self.players(players),
            Amount::Most(players, amount) | Amount::Fewest(players, amount) => {
                both(self.players(players), self.amount(amount))
            }
            Amount::PlayersWho(players, condition) => {
                both(self.players(players), self.condition(condition))
            }
            Amount::If {
                condition,
                then,
                otherwise,
            } => both(
                self.condition(condition),
                both(self.amount(then), self.amount(otherwise)),
            ),
            Amount::Power(objects)
            | Amount::Toughness(objects)
            | Amount::ManaValue(objects)
            | Amount::Counters(objects, _)
            | Amount::ManaSpent(objects) => both(self.kept(objects), self.objects(objects)),
        }
    }
}
