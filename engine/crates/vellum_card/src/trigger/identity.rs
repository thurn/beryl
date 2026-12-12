//! When two trigger events are the same entry: equality and hashing of [`TriggerEvent`].

use super::TriggerEvent;

impl PartialEq for TriggerEvent {
    #[inline]
    fn eq(&self, other: &TriggerEvent) -> bool {
        match self {
            TriggerEvent::Chapter { first, last } => {
                matches!(other, TriggerEvent::Chapter { first: a, last: b } if first == a && last == b)
            }
            TriggerEvent::DealsCombatDamageToPlayer(a) => {
                matches!(other, TriggerEvent::DealsCombatDamageToPlayer(b) if a == b)
            }
            TriggerEvent::Draws(a) => matches!(other, TriggerEvent::Draws(b) if a == b),
            TriggerEvent::CastsFrom(a) => matches!(other, TriggerEvent::CastsFrom(b) if a == b),
            TriggerEvent::FirstStep(a) => matches!(other, TriggerEvent::FirstStep(b) if a == b),
            TriggerEvent::ClassLevel(a) => matches!(other, TriggerEvent::ClassLevel(b) if a == b),
            TriggerEvent::Step(a) => matches!(other, TriggerEvent::Step(b) if a == b),
            TriggerEvent::Takes(a) => matches!(other, TriggerEvent::Takes(b) if a == b),
            TriggerEvent::Room(a) => matches!(other, TriggerEvent::Room(b) if a == b),
            TriggerEvent::PutIntoGraveyard { from: a } => {
                matches!(other, TriggerEvent::PutIntoGraveyard { from: b } if a == b)
            }
            TriggerEvent::State(a) => {
                matches!(other, TriggerEvent::State(b) if std::ptr::eq(*a, *b))
            }
            TriggerEvent::BecomesBlocked { by: a } => {
                matches!(other, TriggerEvent::BecomesBlocked { by: b } if a == b)
            }
            TriggerEvent::BlocksOrBecomesBlocked { by: a } => {
                matches!(other, TriggerEvent::BlocksOrBecomesBlocked { by: b } if a == b)
            }
            TriggerEvent::LastCounterRemoved(a) => {
                matches!(other, TriggerEvent::LastCounterRemoved(b) if a == b)
            }
            TriggerEvent::CountersPut(a) => {
                matches!(other, TriggerEvent::CountersPut(b) if a == b)
            }
            TriggerEvent::IsDealtDamage { to, combat } => matches!(
                other,
                TriggerEvent::IsDealtDamage { to: b, combat: c } if to == b && combat == c
            ),
            TriggerEvent::Enters
            | TriggerEvent::PlaysLand
            | TriggerEvent::EntersUntapped
            | TriggerEvent::Dies
            | TriggerEvent::DiesOrExiled
            | TriggerEvent::Leaves
            | TriggerEvent::Attacks
            | TriggerEvent::Blocks
            | TriggerEvent::PlayerAttacks
            | TriggerEvent::AttacksAlone
            | TriggerEvent::DealsDamageToPlayer
            | TriggerEvent::GainsLife
            | TriggerEvent::LosesLife
            | TriggerEvent::MainPhase
            | TriggerEvent::CreatesTokens
            | TriggerEvent::Casts
            | TriggerEvent::Discards
            | TriggerEvent::BecomesTarget
            | TriggerEvent::BecomesTargetOfSpell
            | TriggerEvent::BecomesTargetOfSpellOrAbility
            | TriggerEvent::Mutates
            | TriggerEvent::DealsDamage
            | TriggerEvent::TurnedFaceUp
            | TriggerEvent::Transforms
            | TriggerEvent::EntersOrTransformsInto
            | TriggerEvent::BecomesMonstrous
            | TriggerEvent::CombatDamageBatch
            | TriggerEvent::Reflexive
            | TriggerEvent::Exploits
            | TriggerEvent::BecomesTapped
            | TriggerEvent::BecomesUntapped
            | TriggerEvent::Sacrifices
            | TriggerEvent::Miracle
            | TriggerEvent::LeavesGraveyard
            | TriggerEvent::CommitsCrime
            | TriggerEvent::RingTempts
            | TriggerEvent::CastsOrCopies
            | TriggerEvent::Cycles => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }
}

impl Eq for TriggerEvent {}

/// The entry, including step or chapter numbers where applicable. A state trigger's condition
/// is left out so its address cannot change the hash between runs.
impl std::hash::Hash for TriggerEvent {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        std::mem::discriminant(self).hash(h);
        match self {
            TriggerEvent::Step(step) | TriggerEvent::FirstStep(step) => step.hash(h),
            TriggerEvent::DealsCombatDamageToPlayer(recipient) => recipient.hash(h),
            TriggerEvent::ClassLevel(level) => level.hash(h),
            TriggerEvent::CastsFrom(zone) => zone.hash(h),
            TriggerEvent::Draws(draws) => draws.hash(h),
            TriggerEvent::Takes(designation) => designation.hash(h),
            TriggerEvent::Room(room) => room.name.hash(h),
            TriggerEvent::Chapter { first, last } => (first, last).hash(h),
            TriggerEvent::PutIntoGraveyard { from } => from.hash(h),
            TriggerEvent::BecomesBlocked { by } | TriggerEvent::BlocksOrBecomesBlocked { by } => {
                by.hash(h);
            }
            TriggerEvent::LastCounterRemoved(kind) => kind.hash(h),
            TriggerEvent::CountersPut(kind) => kind.hash(h),
            TriggerEvent::IsDealtDamage { to, combat } => (to, combat).hash(h),
            TriggerEvent::Enters
            | TriggerEvent::PlaysLand
            | TriggerEvent::EntersUntapped
            | TriggerEvent::Dies
            | TriggerEvent::DiesOrExiled
            | TriggerEvent::Leaves
            | TriggerEvent::Attacks
            | TriggerEvent::Blocks
            | TriggerEvent::PlayerAttacks
            | TriggerEvent::AttacksAlone
            | TriggerEvent::DealsDamageToPlayer
            | TriggerEvent::GainsLife
            | TriggerEvent::LosesLife
            | TriggerEvent::MainPhase
            | TriggerEvent::CreatesTokens
            | TriggerEvent::Casts
            | TriggerEvent::Discards
            | TriggerEvent::BecomesTarget
            | TriggerEvent::BecomesTargetOfSpell
            | TriggerEvent::BecomesTargetOfSpellOrAbility
            | TriggerEvent::Mutates
            | TriggerEvent::DealsDamage
            | TriggerEvent::TurnedFaceUp
            | TriggerEvent::Transforms
            | TriggerEvent::EntersOrTransformsInto
            | TriggerEvent::BecomesMonstrous
            | TriggerEvent::Reflexive
            | TriggerEvent::Exploits
            | TriggerEvent::BecomesTapped
            | TriggerEvent::BecomesUntapped
            | TriggerEvent::Sacrifices
            | TriggerEvent::CombatDamageBatch
            | TriggerEvent::Miracle
            | TriggerEvent::LeavesGraveyard
            | TriggerEvent::CommitsCrime
            | TriggerEvent::RingTempts
            | TriggerEvent::CastsOrCopies
            | TriggerEvent::Cycles
            | TriggerEvent::State(_) => {}
        }
    }
}
