//! Classifies each [`TriggerEvent`] by the [`EventKind`] it is indexed under.
//!
//! Both [`super::listens_to`] (which indexes triggers in the game table) and the rules' trigger
//! matcher (`vellum_rules`' `stack::trigger`) match on [`ClassifiedTrigger`], so every
//! [`TriggerEvent`] indexed under a given [`EventKind`] is statically tied to that kind's arm.
//!
//! Implements: none. Groups trigger events by listener kind.

use vellum_card::{
    CombatDamageRecipient, Condition, CounterKind, DamageTaker, Draws, Filter, PlayerDesignation,
    TriggerEvent, TurnStep, Zone,
};

use crate::event::EventKind;

/// The [`TriggerEvent`] variants indexed under [`EventKind::Enters`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntersTrigger {
    Enters,
    EntersUntapped,
    PlaysLand,
    /// "Enters or transforms into [this face]": matched against an entry and against a
    /// transform ([`crate::event::Event::Transformed`]).
    EntersOrTransforms,
}

/// The [`TriggerEvent`] variants indexed under [`EventKind::Attack`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackTrigger {
    Attacks,
    PlayerAttacks,
    AttacksAlone,
}

/// The [`TriggerEvent`] variants indexed under [`EventKind::Damage`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageTrigger {
    DealsDamage,
    DealsCombatDamageToPlayer(CombatDamageRecipient),
    DealsDamageToPlayer,
}

/// The [`TriggerEvent`] variants indexed under [`EventKind::Step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepTrigger {
    Step(TurnStep),
    FirstStep(TurnStep),
    MainPhase,
}

/// The [`TriggerEvent`] variants indexed under [`EventKind::Cast`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastTrigger {
    Casts,
    CastsFrom(Zone),
}

/// The [`TriggerEvent`] variants indexed under [`EventKind::Targeted`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetedTrigger {
    BecomesTarget,
    BecomesTargetOfSpell,
    BecomesTargetOfSpellOrAbility,
}

/// The [`TriggerEvent`] variants indexed under [`EventKind::Blocked`]. `by` is the filter the
/// opposing creature must pass: `None` triggers once per creature, `Some` once for each
/// opposing creature the filter accepts.
#[derive(Clone, Copy, Debug)]
pub enum BlockedTrigger {
    BecomesBlocked { by: Option<&'static Filter> },
    BlocksOrBecomesBlocked { by: Option<&'static Filter> },
}

/// A [`TriggerEvent`] that is matched outside the listener table or invoked directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventlessTrigger {
    Miracle,
    Reflexive,
    Room,
    DiesOrExiled,
}

/// A [`TriggerEvent`] grouped under the single [`EventKind`] that indexes it.
///
/// Triggers that wait for no game event return `Err(`[`EventlessTrigger`]`)` from
/// [`Self::classify`].
#[derive(Clone, Copy, Debug)]
pub enum ClassifiedTrigger {
    Enters(EntersTrigger),
    Attack(AttackTrigger),
    Block,
    Damage(DamageTrigger),
    Step(StepTrigger),
    Tokens,
    Cast(CastTrigger),
    Discard,
    PutIntoGraveyard {
        from: Option<Zone>,
    },
    LeavesGraveyard,
    Draw(Draws),
    Targeted(TargetedTrigger),
    Mutated,
    TurnedFaceUp,
    ClassLevel(u8),
    BecomesMonstrous,
    DesignationTaken(PlayerDesignation),
    CombatDamageBatch,
    Dies,
    Leaves,
    State(&'static Condition),
    Chapter {
        first: u8,
        last: u8,
    },
    Blocked(BlockedTrigger),
    CountersRemoved(CounterKind),
    /// A permanent or player is dealt damage, or a source deals damage to a player, seen from
    /// the recipient ([`TriggerEvent::IsDealtDamage`]).
    DealtDamage {
        to: DamageTaker,
        combat: bool,
    },
    /// A creature exploits a creature ([`TriggerEvent::Exploits`]). It is indexed under
    /// sacrifices, so that only a game with a listener for them finds its listeners, but no
    /// game event matches it: an exploit ability that sacrificed a creature makes it trigger.
    Exploits,
    /// A permanent becomes tapped ([`TriggerEvent::BecomesTapped`]), classified from a tap by
    /// [`crate::event::Event::matched_secondary`].
    Tapped,
    /// A permanent becomes untapped ([`TriggerEvent::BecomesUntapped`]).
    Untapped,
    /// A player sacrifices a permanent ([`TriggerEvent::Sacrifices`]), matched as the permanent
    /// is about to leave the battlefield (see CR 603.10a).
    Sacrificed,
    /// A player commits a crime ([`TriggerEvent::CommitsCrime`]).
    Crime,
    /// A player casts or copies a spell ([`TriggerEvent::CastsOrCopies`]). It is indexed under
    /// copies, so that a game with no such trigger matches no cast twice; the cast half is
    /// matched from each cast in a game that has one. The spell's filter is the trigger's
    /// subject.
    CastOrCopy,
    /// A player gains life ([`TriggerEvent::GainsLife`]).
    LifeGained,
    /// The Ring tempts a player ([`TriggerEvent::RingTempts`]).
    RingTempted,
    /// A player loses life ([`TriggerEvent::LosesLife`]).
    LifeLost,
    /// Counters of a kind, or any with `None`, are put on a permanent
    /// ([`TriggerEvent::CountersPut`]). Whether it triggers once per counter or once per
    /// placement is the trigger's `batched`.
    CountersPut(Option<CounterKind>),
    /// A permanent transforms into the face with the ability ([`TriggerEvent::Transforms`]).
    Transformed,
    /// A player cycles a card ([`TriggerEvent::Cycles`]): the card itself ("this card"), or
    /// one the subject's filter accepts.
    Cycled,
}

impl ClassifiedTrigger {
    /// Classifies `event` under the [`EventKind`] that indexes it, or returns the
    /// [`EventlessTrigger`] kind for triggers invoked directly without an event listener.
    #[inline]
    pub const fn classify(event: TriggerEvent) -> Result<Self, EventlessTrigger> {
        Ok(match event {
            TriggerEvent::Enters => Self::Enters(EntersTrigger::Enters),
            TriggerEvent::EntersUntapped => Self::Enters(EntersTrigger::EntersUntapped),
            TriggerEvent::PlaysLand => Self::Enters(EntersTrigger::PlaysLand),
            TriggerEvent::Dies => Self::Dies,
            TriggerEvent::DiesOrExiled => return Err(EventlessTrigger::DiesOrExiled),
            TriggerEvent::Leaves => Self::Leaves,
            TriggerEvent::Attacks => Self::Attack(AttackTrigger::Attacks),
            TriggerEvent::Blocks => Self::Block,
            TriggerEvent::PlayerAttacks => Self::Attack(AttackTrigger::PlayerAttacks),
            TriggerEvent::AttacksAlone => Self::Attack(AttackTrigger::AttacksAlone),
            TriggerEvent::DealsDamage => Self::Damage(DamageTrigger::DealsDamage),
            TriggerEvent::DealsCombatDamageToPlayer(recipient) => {
                Self::Damage(DamageTrigger::DealsCombatDamageToPlayer(recipient))
            }
            TriggerEvent::DealsDamageToPlayer => Self::Damage(DamageTrigger::DealsDamageToPlayer),
            TriggerEvent::TurnedFaceUp => Self::TurnedFaceUp,
            TriggerEvent::Step(step) => Self::Step(StepTrigger::Step(step)),
            TriggerEvent::FirstStep(step) => Self::Step(StepTrigger::FirstStep(step)),
            TriggerEvent::MainPhase => Self::Step(StepTrigger::MainPhase),
            TriggerEvent::CreatesTokens => Self::Tokens,
            TriggerEvent::Casts => Self::Cast(CastTrigger::Casts),
            TriggerEvent::CastsFrom(zone) => Self::Cast(CastTrigger::CastsFrom(zone)),
            TriggerEvent::Discards => Self::Discard,
            TriggerEvent::PutIntoGraveyard { from } => Self::PutIntoGraveyard { from },
            TriggerEvent::LeavesGraveyard => Self::LeavesGraveyard,
            TriggerEvent::Draws(draws) => Self::Draw(draws),
            TriggerEvent::State(condition) => Self::State(condition),
            TriggerEvent::BecomesTarget => Self::Targeted(TargetedTrigger::BecomesTarget),
            TriggerEvent::BecomesTargetOfSpell => {
                Self::Targeted(TargetedTrigger::BecomesTargetOfSpell)
            }
            TriggerEvent::BecomesTargetOfSpellOrAbility => {
                Self::Targeted(TargetedTrigger::BecomesTargetOfSpellOrAbility)
            }
            TriggerEvent::ClassLevel(level) => Self::ClassLevel(level),
            TriggerEvent::BecomesMonstrous => Self::BecomesMonstrous,
            TriggerEvent::Chapter { first, last } => Self::Chapter { first, last },
            TriggerEvent::Mutates => Self::Mutated,
            TriggerEvent::Takes(designation) => Self::DesignationTaken(designation),
            TriggerEvent::CombatDamageBatch => Self::CombatDamageBatch,
            TriggerEvent::Miracle => return Err(EventlessTrigger::Miracle),
            TriggerEvent::Reflexive => return Err(EventlessTrigger::Reflexive),
            TriggerEvent::Room(_) => return Err(EventlessTrigger::Room),
            TriggerEvent::BecomesBlocked { by } => {
                Self::Blocked(BlockedTrigger::BecomesBlocked { by })
            }
            TriggerEvent::BlocksOrBecomesBlocked { by } => {
                Self::Blocked(BlockedTrigger::BlocksOrBecomesBlocked { by })
            }
            TriggerEvent::LastCounterRemoved(kind) => Self::CountersRemoved(kind),
            TriggerEvent::IsDealtDamage { to, combat } => Self::DealtDamage { to, combat },
            TriggerEvent::Exploits => Self::Exploits,
            TriggerEvent::BecomesTapped => Self::Tapped,
            TriggerEvent::BecomesUntapped => Self::Untapped,
            TriggerEvent::Sacrifices => Self::Sacrificed,
            TriggerEvent::CommitsCrime => Self::Crime,
            TriggerEvent::RingTempts => Self::RingTempted,
            TriggerEvent::CastsOrCopies => Self::CastOrCopy,
            TriggerEvent::GainsLife => Self::LifeGained,
            TriggerEvent::LosesLife => Self::LifeLost,
            TriggerEvent::CountersPut(kind) => Self::CountersPut(kind),
            TriggerEvent::Transforms => Self::Transformed,
            TriggerEvent::EntersOrTransformsInto => Self::Enters(EntersTrigger::EntersOrTransforms),
            TriggerEvent::Cycles => Self::Cycled,
        })
    }

    /// The [`EventKind`] this classified trigger is indexed under.
    #[inline]
    pub const fn kind(&self) -> EventKind {
        match self {
            Self::Enters(_) => EventKind::Enters,
            Self::Attack(_) => EventKind::Attack,
            Self::Block => EventKind::Block,
            Self::Damage(_) => EventKind::Damage,
            Self::Step(_) => EventKind::Step,
            Self::Tokens => EventKind::Tokens,
            Self::Cast(_) => EventKind::Cast,
            Self::Discard => EventKind::Discard,
            Self::PutIntoGraveyard { .. } => EventKind::PutIntoGraveyard,
            Self::LeavesGraveyard => EventKind::LeavesGraveyard,
            Self::Draw(_) => EventKind::Draw,
            Self::Targeted(_) => EventKind::Targeted,
            Self::Mutated => EventKind::Mutated,
            Self::TurnedFaceUp => EventKind::TurnedFaceUp,
            Self::ClassLevel(_) => EventKind::ClassLevel,
            Self::BecomesMonstrous => EventKind::BecomesMonstrous,
            Self::DesignationTaken(_) => EventKind::DesignationTaken,
            Self::CombatDamageBatch => EventKind::CombatDamageBatch,
            Self::Dies => EventKind::Dies,
            Self::Leaves => EventKind::Leaves,
            Self::State(_) => EventKind::State,
            Self::Chapter { .. } => EventKind::Chapter,
            Self::Blocked(_) => EventKind::Blocked,
            Self::CountersRemoved(_) => EventKind::CountersRemoved,
            Self::DealtDamage { .. } => EventKind::DealtDamage,
            Self::Exploits | Self::Sacrificed => EventKind::Sacrificed,
            Self::Tapped => EventKind::Tapped,
            Self::Untapped => EventKind::Untapped,
            Self::Crime => EventKind::Crime,
            Self::RingTempted => EventKind::RingTempted,
            Self::CastOrCopy => EventKind::SpellCopied,
            Self::LifeGained => EventKind::LifeGained,
            Self::LifeLost => EventKind::LifeLost,
            Self::CountersPut(_) => EventKind::CountersPut,
            Self::Transformed => EventKind::Transformed,
            Self::Cycled => EventKind::Cycled,
        }
    }
}
