//! Keywords that grow a creature with +1/+1 counters as it or its side does something: evolve,
//! mentor and renown ([CR 702.100a], [CR 702.134a], [CR 702.112a]).
//!
//! Each is one triggered ability whose effect is a static of this file, which the renderer
//! recognizes by its address. Renown's number comes from a static table, because a `const fn`
//! cannot make a static from its argument.
//!
//! [CR 702.100a]: https://yawgatog.com/resources/magic-rules/#R702100a
//! [CR 702.134a]: https://yawgatog.com/resources/magic-rules/#R702134a
//! [CR 702.112a]: https://yawgatog.com/resources/magic-rules/#R702112a

use crate::characteristics::Types;
use crate::counter::CounterKind;
use crate::effect::{Amount, Comparison, Condition, Effect, KeywordEffect, Objects, Players};
use crate::filter::Filter;
use crate::index::SpecIx;
use crate::target::TargetSpec;
use crate::trigger::{Subject, Trigger, TriggerEvent};
use crate::{Ability, Behavior};

/// The largest N of [`Ability::renown`]: no printed card's is above 2.
pub const RENOWN_MOST: u8 = 10;

const ENTRIES: usize = RENOWN_MOST as usize + 1;

/// Evolve's trigger, "Whenever a creature you control enters".
static EVOLVE_TRIGGER: Trigger = Trigger::of(
    TriggerEvent::Enters,
    Subject::A(Filter::All(&[
        Filter::Types(Types::CREATURE),
        Filter::Whose(&Players::You),
    ])),
);

/// Evolve's intervening "if": "if that creature's power is greater than this creature's power
/// and/or that creature's toughness is greater than this creature's toughness". Each creature
/// is read as it last existed once it has left the battlefield.
static EVOLVES: Condition = Condition::Any(&[
    Condition::Compare(
        Amount::Power(Objects::TriggeredOn),
        Comparison::MoreThan,
        Amount::Power(Objects::This),
    ),
    Condition::Compare(
        Amount::Toughness(Objects::TriggeredOn),
        Comparison::MoreThan,
        Amount::Toughness(Objects::This),
    ),
]);

/// Evolve's effect, "put a +1/+1 counter on this creature".
pub(crate) static EVOLVE_COUNTER: Effect = Effect::AddCounters {
    objects: Objects::This,
    kind: CounterKind::PlusOne,
    count: Amount::Fixed(1),
};

/// Mentor's target, "target attacking creature with power less than this creature's power".
static MENTOR_TARGET: TargetSpec = TargetSpec::permanent(Filter::All(&[
    Filter::Types(Types::CREATURE),
    Filter::Attacking,
    Filter::PowerLessThanThis,
]));

/// Mentor's effect, "put a +1/+1 counter on target attacking creature".
pub(crate) static MENTOR_COUNTER: Effect = Effect::AddCounters {
    objects: Objects::Target(SpecIx::new(0)),
    kind: CounterKind::PlusOne,
    count: Amount::Fixed(1),
};

/// Renown's intervening "if", "if it isn't renowned".
static NOT_RENOWNED: Condition = Condition::Not(&Condition::Renowned(Objects::This));

/// "Put N +1/+1 counters on it and it becomes renowned", by N. The entry at 0 is never used.
static RENOWN_STEPS: [[Effect; 2]; ENTRIES] = {
    let mut steps = [[
        Effect::AddCounters {
            objects: Objects::This,
            kind: CounterKind::PlusOne,
            count: Amount::Fixed(0),
        },
        Effect::Keyword(&KeywordEffect::BecomeRenowned(Objects::This)),
    ]; ENTRIES];
    let mut n: u8 = 1;
    while n <= RENOWN_MOST {
        steps[n as usize][0] = Effect::AddCounters {
            objects: Objects::This,
            kind: CounterKind::PlusOne,
            count: Amount::Fixed(n),
        };
        n += 1;
    }
    steps
};

/// Renown's effects by N, each the sequence of its entry of [`RENOWN_STEPS`].
pub(crate) static RENOWN: [Effect; ENTRIES] = {
    let mut effects = [Effect::Sequence(&RENOWN_STEPS[0]); ENTRIES];
    let mut n = 1;
    while n < ENTRIES {
        effects[n] = Effect::Sequence(&RENOWN_STEPS[n]);
        n += 1;
    }
    effects
};

impl Ability {
    /// Evolve ([CR 702.100a]): "“Evolve” means “Whenever a creature you control enters, if
    /// that creature’s power is greater than this creature’s power and/or that creature’s
    /// toughness is greater than this creature’s toughness, put a +1/+1 counter on this
    /// creature.”" The condition is an intervening "if" (see CR 603.4), checked as it triggers
    /// and again as it resolves, so a creature that grew in response gets no counter. A creature
    /// with several instances has each trigger separately ([CR 702.100d]). Experiment One,
    /// Cloudfin Raptor and Gyre Sage have it.
    ///
    /// [CR 702.100a]: https://yawgatog.com/resources/magic-rules/#R702100a
    /// [CR 702.100d]: https://yawgatog.com/resources/magic-rules/#R702100d
    pub const fn evolve() -> Ability {
        Ability::triggered(&EVOLVE_TRIGGER)
            .only_if(&EVOLVES)
            .effect(&EVOLVE_COUNTER)
    }

    /// Mentor ([CR 702.134a]): "“Mentor” means “Whenever this creature attacks, put a +1/+1
    /// counter on target attacking creature with power less than this creature’s power.”" The
    /// target is checked again as the ability resolves, against both creatures' power then
    /// (see CR 608.2b), and the creature can never target itself. Legion Warboss, Barging
    /// Sergeant and Boros Challenger have it.
    ///
    /// [CR 702.134a]: https://yawgatog.com/resources/magic-rules/#R702134a
    pub const fn mentor() -> Ability {
        Ability::triggered(&Trigger::ATTACKS)
            .target(&MENTOR_TARGET)
            .effect(&MENTOR_COUNTER)
    }

    /// Renown N ([CR 702.112a]): "“Renown N” means “When this creature deals combat damage to a
    /// player, if it isn’t renowned, put N +1/+1 counters on it and it becomes renowned.”"
    /// Combat damage to a planeswalker or a battle does not trigger it. N runs from 1 to
    /// [`RENOWN_MOST`]; a larger N fails to build. Topan Freeblade, Consul's Lieutenant and
    /// Rhox Maulers have it.
    ///
    /// [CR 702.112a]: https://yawgatog.com/resources/magic-rules/#R702112a
    pub const fn renown(n: u8) -> Ability {
        assert!(n >= 1 && n <= RENOWN_MOST, "renown runs from 1 to 10");
        Ability::triggered(&Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER)
            .only_if(&NOT_RENOWNED)
            .effect(&RENOWN[n as usize])
    }

    /// Whether this ability is evolve ([`Ability::evolve`]).
    pub fn is_evolve(&self) -> bool {
        matches!(self.body(), Behavior::Data(effect) if std::ptr::eq(effect, &raw const EVOLVE_COUNTER))
    }

    /// Whether this ability is mentor ([`Ability::mentor`]).
    pub fn is_mentor(&self) -> bool {
        matches!(self.body(), Behavior::Data(effect) if std::ptr::eq(effect, &raw const MENTOR_COUNTER))
    }

    /// The N of a renown ability ([`Ability::renown`]), or `None` for any other.
    pub fn renown_count(&self) -> Option<u8> {
        let Behavior::Data(effect) = self.body() else {
            return None;
        };
        let n = (RENOWN.iter()).position(|e| std::ptr::eq(e, effect))?;
        u8::try_from(n).ok().filter(|&n| n >= 1)
    }
}
