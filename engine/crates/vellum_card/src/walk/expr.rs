//! Walking expression nodes: [`Filter`], [`Objects`], [`Players`], [`Amount`] and [`Condition`].

use crate::effect::{Amount, Condition, Objects, Players};
use crate::filter::Filter;

use super::{Node, Visit};

impl Filter {
    /// Calls `visit` with this filter and then with every part inside it.
    pub fn walk(&self, visit: Visit) {
        visit(Node::Filter(self));
        match self {
            Filter::Any
            | Filter::HasChosenName
            | Filter::Types(_)
            | Filter::Supertypes(_)
            | Filter::SubtypeWord(_)
            | Filter::ColorWords(_)
            | Filter::Colorless
            | Filter::Colored
            | Filter::Attacking
            | Filter::Unblocked
            | Filter::EnteredThisTurn
            | Filter::AttackedThisTurn
            | Filter::WithCounter(_)
            | Filter::Tapped
            | Filter::Token
            | Filter::Commander
            | Filter::Named(_)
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
            | Filter::FaceDown
            | Filter::Saddled
            | Filter::InZone(_) => {}
            Filter::Whose(players) | Filter::Owned(players) | Filter::RingBearer(players) => {
                players.walk(visit);
            }
            Filter::ManaValueIs(amount)
            | Filter::ManaValueAtMostOf(amount)
            | Filter::ManaValueGreaterThan(amount) => amount.walk(visit),
            Filter::SameNameAs(objects) => objects.walk(visit),
            Filter::Not(filter) => filter.walk(visit),
            Filter::All(filters) | Filter::AnyOf(filters) => {
                for filter in *filters {
                    filter.walk(visit);
                }
            }
        }
    }
}

impl Objects {
    pub(super) fn walk(&self, visit: Visit) {
        visit(Node::Objects(self));
        match self {
            Objects::This
            | Objects::Target(_)
            | Objects::AttachedTo
            | Objects::Those
            | Objects::Each
            | Objects::LastOfThose
            | Objects::Paid(_)
            | Objects::TriggeredOn
            | Objects::TriggeredOnIn(_)
            | Objects::Carried
            | Objects::CarriedYouControl
            | Objects::ExiledWithThis
            | Objects::Pair
            | Objects::PutOntoBattlefieldWithThis
            | Objects::Convoked => {}
            Objects::DrawnThisTurn(players) => players.walk(visit),
            Objects::All { filter, .. } | Objects::Everywhere(filter) => filter.walk(visit),
            Objects::InZoneOf {
                players, filter, ..
            } => {
                players.walk(visit);
                filter.walk(visit);
            }
            Objects::CardsIn { players, .. } | Objects::LibraryTop { players, .. } => {
                players.walk(visit);
            }
            Objects::Other(objects) | Objects::ExceptThose(objects) => objects.walk(visit),
            Objects::Matching(objects, filter) => {
                objects.walk(visit);
                filter.walk(visit);
            }
        }
    }
}

impl Players {
    pub(super) fn walk(&self, visit: Visit) {
        visit(Node::Players(self));
        match self {
            Players::You
            | Players::EachOpponent
            | Players::EachPlayer
            | Players::Target(_)
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::GiftRecipient => {}
            Players::ControllerOf(objects) | Players::OwnerOf(objects) => objects.walk(visit),
            Players::EachOther(players) => players.walk(visit),
        }
    }
}

impl Amount {
    /// Calls `visit` with this amount and then with every part inside it.
    pub fn walk(&self, visit: Visit) {
        visit(Node::Amount(self));
        match self {
            Amount::Fixed(_)
            | Amount::X
            | Amount::ThatMany
            | Amount::Carried
            | Amount::SpellsCastBefore
            | Amount::TimesReplicated
            | Amount::TimesKicked
            | Amount::ColorsSpent => {}
            Amount::Count(objects)
            | Amount::CardTypesAmong(objects)
            | Amount::DifferentPowers(objects) => objects.walk(visit),
            Amount::Times(_, amount)
            | Amount::Plus(_, amount)
            | Amount::DividedBy { of: amount, .. }
            | Amount::Half { of: amount, .. } => amount.walk(visit),
            Amount::Life(players)
            | Amount::Devotion { players, .. }
            | Amount::PlayerCounters(players, _)
            | Amount::ThoseOf(players)
            | Amount::SpellsCast(players)
            | Amount::SpellsCastThisGame(players)
            | Amount::Speed(players)
            | Amount::CardsDrawn(players)
            | Amount::Party(players) => players.walk(visit),
            Amount::Most(players, amount) | Amount::Fewest(players, amount) => {
                players.walk(visit);
                amount.walk(visit);
            }
            Amount::PlayersWho(players, condition) => {
                players.walk(visit);
                condition.walk(visit);
            }
            Amount::If {
                condition,
                then,
                otherwise,
            } => {
                condition.walk(visit);
                then.walk(visit);
                otherwise.walk(visit);
            }
            Amount::Power(objects)
            | Amount::Toughness(objects)
            | Amount::Devoured(objects)
            | Amount::ManaValue(objects)
            | Amount::Counters(objects, _)
            | Amount::ManaSpent(objects) => objects.walk(visit),
        }
    }
}

impl Condition {
    /// Calls `visit` with this condition and then with every part inside it.
    pub fn walk(&self, visit: Visit) {
        visit(Node::Condition(self));
        match self {
            Condition::Did
            | Condition::WonFlip
            | Condition::WonClash
            | Condition::AbilityNotUsedThisTurn
            | Condition::EchoDue
            | Condition::ItIs(_)
            | Condition::Paid(_)
            | Condition::SpentMana(_) => {}
            Condition::DrewInDrawStep(players)
            | Condition::TurnOf(players)
            | Condition::StartingPlayer(players)
            | Condition::Holds(players, _)
            | Condition::RingTempted { players, .. }
            | Condition::CompletedDungeon(players)
            | Condition::CompletedDungeonNamed(players, _)
            | Condition::AttackedThisTurn(players)
            | Condition::GainedLifeThisTurn(players)
            | Condition::DealtDamageThisTurn(players)
            | Condition::LostLifeThisTurn(players)
            | Condition::CastSpellOfColor(players, _)
            | Condition::PermanentLeftBattlefield(players) => players.walk(visit),
            Condition::Compare(left, _, right) => {
                left.walk(visit);
                right.walk(visit);
            }
            Condition::Is(objects, filter) => {
                objects.walk(visit);
                filter.walk(visit);
            }
            Condition::EnteredThisTurn(objects)
            | Condition::Token(objects)
            | Condition::OnBattlefield(objects)
            | Condition::Cast(objects)
            | Condition::Monstrous(objects)
            | Condition::Renowned(objects)
            | Condition::Paired(objects)
            | Condition::HasChosenName(objects) => {
                objects.walk(visit);
            }
            Condition::WasControlledBy(objects, players) => {
                objects.walk(visit);
                players.walk(visit);
            }
            Condition::MeldPair(partner) => partner.walk(visit),
            Condition::Not(condition) => condition.walk(visit),
            Condition::All(conditions) | Condition::Any(conditions) => {
                for condition in *conditions {
                    condition.walk(visit);
                }
            }
        }
    }
}
