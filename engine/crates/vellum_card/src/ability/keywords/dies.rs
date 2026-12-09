//! Keyword abilities that trigger as their permanent dies: persist and undying, which return
//! it, modular, which passes its +1/+1 counters on, and soulshift, which returns a Spirit card
//! from the graveyard ([CR 702.79a], [CR 702.93a], [CR 702.43a], [CR 702.46a]).
//!
//! Each reads its permanent as it last existed on the battlefield (see [CR 603.10a]): "Some
//! zone-change triggers look back in time. These are leaves-the-battlefield abilities". The
//! counters persist, undying and modular ask about are those it had as it died.
//!
//! [CR 702.79a]: https://yawgatog.com/resources/magic-rules/#R70279a
//! [CR 702.93a]: https://yawgatog.com/resources/magic-rules/#R70293a
//! [CR 702.43a]: https://yawgatog.com/resources/magic-rules/#R70243a
//! [CR 702.46a]: https://yawgatog.com/resources/magic-rules/#R70246a
//! [CR 603.10a]: https://yawgatog.com/resources/magic-rules/#R60310a

use super::counters::{COUNTERS_MOST, FIXED};
use crate::characteristics::Types;
use crate::counter::CounterKind;
use crate::effect::{Amount, Comparison, Condition, Effect, Objects, Players, PutOnto};
use crate::filter::Filter;
use crate::ids::Zone;
use crate::index::SpecIx;
use crate::target::TargetSpec;
use crate::trigger::Trigger;
use crate::{Ability, Behavior};
use crate::{Replacement, Rewrite, Subtype};

/// The largest N of [`Ability::modular`].
pub const MODULAR_MOST: u8 = COUNTERS_MOST;

/// The largest N of [`Ability::soulshift`]: no printed card's is above 10.
pub const SOULSHIFT_MOST: u8 = 10;

/// Persist's "if it had no -1/-1 counters on it", read as it died.
static NO_MINUS_COUNTERS: Condition = Condition::Compare(
    Amount::Counters(Objects::This, CounterKind::MinusOne),
    Comparison::Equal,
    Amount::Fixed(0),
);

/// Undying's "if it had no +1/+1 counters on it", read as it died.
static NO_PLUS_COUNTERS: Condition = Condition::Compare(
    Amount::Counters(Objects::This, CounterKind::PlusOne),
    Comparison::Equal,
    Amount::Fixed(0),
);

/// "Return it to the battlefield under its owner's control with a [kind] counter on it": the
/// card the permanent became in its owner's graveyard (see CR 400.7e).
const fn return_with(kind: CounterKind) -> PutOnto {
    PutOnto {
        objects: Objects::TriggeredOnIn(Zone::Graveyard),
        under: None,
        tapped: false,
        linked: false,
        attacking: None,
        counters: Some((kind, 1)),
    }
}

static PERSIST_PUT: PutOnto = return_with(CounterKind::MinusOne);
static UNDYING_PUT: PutOnto = return_with(CounterKind::PlusOne);

/// Persist's return, with a -1/-1 counter.
pub(crate) static PERSIST_RETURN: Effect = Effect::PutOntoBattlefield(&PERSIST_PUT);

/// Undying's return, with a +1/+1 counter.
pub(crate) static UNDYING_RETURN: Effect = Effect::PutOntoBattlefield(&UNDYING_PUT);

/// Modular's dies trigger: "you may put a +1/+1 counter on target artifact creature for each
/// +1/+1 counter on this permanent", counted as it died.
pub(crate) static MODULAR_MOVE: Effect = Effect::May {
    player: Players::You,
    effect: &Effect::AddCounters {
        objects: Objects::Target(SpecIx::new(0)),
        kind: CounterKind::PlusOne,
        count: Amount::Counters(Objects::This, CounterKind::PlusOne),
    },
};

/// Modular's target, "target artifact creature".
static ARTIFACT_CREATURE: TargetSpec = TargetSpec::permanent(Filter::All(&[
    Filter::Types(Types::ARTIFACT),
    Filter::Types(Types::CREATURE),
]));

/// Soulshift's effect: "you may return target Spirit card ... from your graveyard to your hand".
pub(crate) static SOULSHIFT_RETURN: Effect = Effect::May {
    player: Players::You,
    effect: &Effect::ReturnToHand(Objects::Target(SpecIx::new(0))),
};

/// The filters of soulshift's target by N: "Spirit card with mana value N or less from your
/// graveyard". The entry at 0 is never used.
static SOULSHIFT_FILTERS: [[Filter; 3]; SOULSHIFT_MOST as usize + 1] = {
    let mut filters = [[
        Filter::Subtype(Subtype::Spirit),
        Filter::ManaValueAtMost(0),
        Filter::Whose(&Players::You),
    ]; SOULSHIFT_MOST as usize + 1];
    let mut n: u8 = 1;
    while n <= SOULSHIFT_MOST {
        filters[n as usize][1] = Filter::ManaValueAtMost(n);
        n += 1;
    }
    filters
};

/// Soulshift's targets by N, one card in a graveyard each.
static SOULSHIFT_TARGETS: [TargetSpec; SOULSHIFT_MOST as usize + 1] = {
    let mut targets = [TargetSpec::graveyard_card(Filter::All(&SOULSHIFT_FILTERS[0]));
        SOULSHIFT_MOST as usize + 1];
    let mut n = 1;
    while n <= SOULSHIFT_MOST as usize {
        targets[n] = TargetSpec::graveyard_card(Filter::All(&SOULSHIFT_FILTERS[n]));
        n += 1;
    }
    targets
};

impl Ability {
    /// Persist ([CR 702.79a]): "“Persist” means “When this permanent is put into a graveyard
    /// from the battlefield, if it had no -1/-1 counters on it, return it to the battlefield
    /// under its owner’s control with a -1/-1 counter on it.”" The condition is an
    /// intervening "if", read as it triggers and again as it resolves, both times of the
    /// permanent as it last existed on the battlefield. Kitchen Finks, Glen Elendra Archmage
    /// and Woodfall Primus have it.
    ///
    /// [CR 702.79a]: https://yawgatog.com/resources/magic-rules/#R70279a
    pub const fn persist() -> Ability {
        Ability::triggered(&Trigger::DIES)
            .only_if(&NO_MINUS_COUNTERS)
            .effect(&PERSIST_RETURN)
    }

    /// Undying ([CR 702.93a]): "“Undying” means “When this permanent is put into a graveyard
    /// from the battlefield, if it had no +1/+1 counters on it, return it to the battlefield
    /// under its owner’s control with a +1/+1 counter on it.”" Geralf's Messenger, Butcher
    /// Ghoul and Young Wolf have it.
    ///
    /// [CR 702.93a]: https://yawgatog.com/resources/magic-rules/#R70293a
    pub const fn undying() -> Ability {
        Ability::triggered(&Trigger::DIES)
            .only_if(&NO_PLUS_COUNTERS)
            .effect(&UNDYING_RETURN)
    }

    /// Modular N's static ability ([CR 702.43a]): "“Modular N” means “This permanent enters
    /// with N +1/+1 counters on it” and “When this permanent is put into a graveyard from the
    /// battlefield, you may put a +1/+1 counter on target artifact creature for each +1/+1
    /// counter on this permanent.”" The face lists [`Ability::modular_dies`] right after it,
    /// and the keyword line says both. N runs from 1 to [`MODULAR_MOST`]; a larger N fails to
    /// build. Arcbound Ravager and Arcbound Worker have it.
    ///
    /// [CR 702.43a]: https://yawgatog.com/resources/magic-rules/#R70243a
    pub const fn modular(n: u8) -> Ability {
        assert!(n >= 1 && n <= MODULAR_MOST, "modular runs from 1 to 10");
        Ability::replacing(&MODULAR_ENTERS[n as usize])
    }

    /// Modular's triggered ability (CR 702.43a), which follows [`Ability::modular`] on the
    /// face. It counts the +1/+1 counters the permanent had as it died, those it entered with
    /// and any put on it since.
    pub const fn modular_dies() -> Ability {
        Ability::triggered(&Trigger::DIES)
            .target(&ARTIFACT_CREATURE)
            .effect(&MODULAR_MOVE)
    }

    /// Soulshift N ([CR 702.46a]): "“Soulshift N” means “When this permanent is put into a
    /// graveyard from the battlefield, you may return target Spirit card with mana value N or
    /// less from your graveyard to your hand.”" N runs from 1 to [`SOULSHIFT_MOST`]; a larger
    /// N fails to build. Venerable Kumo and Body of Jukai have it.
    ///
    /// [CR 702.46a]: https://yawgatog.com/resources/magic-rules/#R70246a
    pub const fn soulshift(n: u8) -> Ability {
        assert!(n >= 1 && n <= SOULSHIFT_MOST, "soulshift runs from 1 to 10");
        Ability::triggered(&Trigger::DIES)
            .target(&SOULSHIFT_TARGETS[n as usize])
            .effect(&SOULSHIFT_RETURN)
    }

    /// The N of a modular ability's replacement ([`Ability::modular`]), or `None` for any
    /// other ability.
    pub fn modular_count(&self) -> Option<u8> {
        let replacement = self.replacement()?;
        let n = (MODULAR_ENTERS.iter()).position(|r| std::ptr::eq(r, replacement))?;
        u8::try_from(n).ok().filter(|&n| n >= 1)
    }

    /// Whether this ability is modular's dies trigger ([`Ability::modular_dies`]).
    pub fn is_modular_dies(&self) -> bool {
        matches!(self.body(), Behavior::Data(effect) if std::ptr::eq(effect, &raw const MODULAR_MOVE))
    }

    /// The N of a soulshift ability ([`Ability::soulshift`]), or `None` for any other.
    pub fn soulshift_count(&self) -> Option<u8> {
        if !matches!(self.body(), Behavior::Data(effect) if std::ptr::eq(effect, &raw const SOULSHIFT_RETURN))
        {
            return None;
        }
        let [spec] = self.targets() else {
            return None;
        };
        let n = (SOULSHIFT_TARGETS.iter()).position(|t| std::ptr::eq(t, spec))?;
        u8::try_from(n).ok().filter(|&n| n >= 1)
    }

    /// Whether this ability is persist ([`Ability::persist`]).
    pub fn is_persist(&self) -> bool {
        matches!(self.body(), Behavior::Data(effect) if std::ptr::eq(effect, &raw const PERSIST_RETURN))
    }

    /// Whether this ability is undying ([`Ability::undying`]).
    pub fn is_undying(&self) -> bool {
        matches!(self.body(), Behavior::Data(effect) if std::ptr::eq(effect, &raw const UNDYING_RETURN))
    }
}

/// Modular's replacements by N, "enters with N +1/+1 counters on it", each reading its entry
/// of [`FIXED`]. The entry at 0 is never used.
static MODULAR_ENTERS: [Replacement; MODULAR_MOST as usize + 1] = {
    let mut replacements =
        [Replacement::this_enters(Rewrite::EntersWithCounters(CounterKind::PlusOne, &FIXED[0]));
            MODULAR_MOST as usize + 1];
    let mut n = 1;
    while n <= MODULAR_MOST as usize {
        replacements[n] =
            Replacement::this_enters(Rewrite::EntersWithCounters(CounterKind::PlusOne, &FIXED[n]));
        n += 1;
    }
    replacements
};
