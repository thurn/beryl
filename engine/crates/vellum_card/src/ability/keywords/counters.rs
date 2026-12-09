//! Keywords that put counters on a permanent as it enters, and those that count them down in
//! its controller's upkeep: fading, vanishing, sunburst and bloodthirst.
//!
//! Fading and vanishing are several abilities each, written as consecutive abilities from
//! separate builders. The first one says the keyword line with its reminder text, and the
//! renderer says nothing of the ones that follow it. Each builder's numbered entry comes from a
//! static table, because a `const fn` cannot make a static from its argument; the renderer
//! recognizes a keyword by the address of its table entry.

use crate::continuous::{Replacement, Rewrite};
use crate::counter::CounterKind;
use crate::effect::{Amount, Comparison, Condition, Effect, Objects, Players};
use crate::trigger::{Subject, Trigger, TriggerEvent};

use super::YOUR_UPKEEP;
use crate::ability::Ability;

/// The largest N of fading, vanishing and bloodthirst: no printed card's is above 7.
pub const COUNTERS_MOST: u8 = 10;

const ENTRIES: usize = COUNTERS_MOST as usize + 1;

/// `Amount::Fixed(n)` at index `n`, for the "enters with N counters" of the keywords here.
pub(crate) static FIXED: [Amount; ENTRIES] = {
    let mut amounts = [Amount::Fixed(0); ENTRIES];
    let mut n: u8 = 0;
    while n <= COUNTERS_MOST {
        amounts[n as usize] = Amount::Fixed(n);
        n += 1;
    }
    amounts
};

/// "This permanent enters with N [kind] counters on it", by N, for one keyword.
const fn entering_with(kind: CounterKind) -> [Replacement; ENTRIES] {
    let mut replacements = [Replacement::NONE; ENTRIES];
    let mut n = 0;
    while n < ENTRIES {
        replacements[n] = Replacement::enters_with_counters(kind, &FIXED[n]);
        n += 1;
    }
    replacements
}

/// Fading's replacements, by N (CR 702.32a).
pub(crate) static FADING: [Replacement; ENTRIES] = entering_with(CounterKind::Fade);

/// Vanishing's replacements, by N (CR 702.63a).
pub(crate) static VANISHING: [Replacement; ENTRIES] = entering_with(CounterKind::Time);

/// Bloodthirst's replacements, by N (CR 702.54a).
pub(crate) static BLOODTHIRST: [Replacement; ENTRIES] = entering_with(CounterKind::PlusOne);

/// Sunburst's replacement (CR 702.44a).
pub(crate) static SUNBURST: Replacement = Replacement::this_enters(Rewrite::Sunburst);

/// "If it has a [kind] counter on it".
const fn has_counter(kind: CounterKind) -> Condition {
    Condition::Compare(
        Amount::Counters(Objects::This, kind),
        Comparison::AtLeast,
        Amount::Fixed(1),
    )
}

const REMOVE_FADE: Effect = Effect::RemoveCounters {
    objects: Objects::This,
    kind: CounterKind::Fade,
    count: Amount::Fixed(1),
};

/// Fading's upkeep effect (CR 702.32a): "remove a fade counter from this permanent. If you
/// can't, sacrifice the permanent."
pub(crate) static FADING_UPKEEP: Effect = Effect::If {
    condition: has_counter(CounterKind::Fade),
    then: &REMOVE_FADE,
    otherwise: Some(&Effect::Sacrifice(Objects::This)),
};

/// Vanishing's upkeep effect (CR 702.63a): "remove a time counter from it".
pub(crate) static VANISHING_UPKEEP: Effect = Effect::RemoveCounters {
    objects: Objects::This,
    kind: CounterKind::Time,
    count: Amount::Fixed(1),
};

/// Vanishing's intervening "if it has a time counter on it" (CR 702.63a).
static HAS_TIME_COUNTER: Condition = has_counter(CounterKind::Time);

/// Vanishing's "When the last time counter is removed from this permanent" (CR 702.63a).
const LAST_TIME_COUNTER: Trigger = Trigger::of(
    TriggerEvent::LastCounterRemoved(CounterKind::Time),
    Subject::This,
);

/// Vanishing's "sacrifice it" (CR 702.63a).
pub(crate) static VANISHING_SACRIFICE: Effect = Effect::Sacrifice(Objects::This);

/// Bloodthirst's "If an opponent was dealt damage this turn" (CR 702.54a).
static OPPONENT_DEALT_DAMAGE: Condition = Condition::DealtDamageThisTurn(Players::EachOpponent);

impl Ability {
    /// Fading N's replacement ([CR 702.32a]): "Fading is a keyword that represents two
    /// abilities. “Fading N” means “This permanent enters with N fade counters on it” and “At
    /// the beginning of your upkeep, remove a fade counter from this permanent. If you can't,
    /// sacrifice the permanent.”" The face lists [`Ability::fading_upkeep`] right after it.
    /// Parallax Wave, Blastoderm and Parallax Nexus have fading. N runs from 0 to
    /// [`COUNTERS_MOST`]; a larger N fails to build.
    ///
    /// [CR 702.32a]: https://yawgatog.com/resources/magic-rules/#R70232a
    pub const fn fading(n: u8) -> Ability {
        assert!(n <= COUNTERS_MOST, "fading runs from 0 to 10");
        Ability::replacing(&FADING[n as usize])
    }

    /// Fading's upkeep trigger (CR 702.32a): "At the beginning of your upkeep, remove a fade
    /// counter from this permanent. If you can't, sacrifice the permanent." It follows
    /// [`Ability::fading`] in the face's list.
    pub const fn fading_upkeep() -> Ability {
        Ability::triggered(&YOUR_UPKEEP).effect(&FADING_UPKEEP)
    }

    /// Vanishing N's replacement ([CR 702.63a]): "Vanishing is a keyword that represents three
    /// abilities. “Vanishing N” means “This permanent enters with N time counters on it,” “At
    /// the beginning of your upkeep, if this permanent has a time counter on it, remove a time
    /// counter from it,” and “When the last time counter is removed from this permanent,
    /// sacrifice it.”" The face lists [`Ability::vanishing_upkeep`] and
    /// [`Ability::vanishing_sacrifice`] right after it. A card with vanishing and no number
    /// ([CR 702.63b]: "Vanishing without a number means “At the beginning of your upkeep,
    /// if this permanent has a time counter on it, remove a time counter from it” and “When
    /// the last time counter is removed from this permanent, sacrifice it.”"), as Tidewalker
    /// has, lists only those two, after its own way of getting time counters. Keldon
    /// Marauders and Calciderm have vanishing. N runs from 0 to [`COUNTERS_MOST`].
    ///
    /// [CR 702.63a]: https://yawgatog.com/resources/magic-rules/#R70263a
    /// [CR 702.63b]: https://yawgatog.com/resources/magic-rules/#R70263b
    pub const fn vanishing(n: u8) -> Ability {
        assert!(n <= COUNTERS_MOST, "vanishing runs from 0 to 10");
        Ability::replacing(&VANISHING[n as usize])
    }

    /// Vanishing's upkeep trigger (CR 702.63a): "At the beginning of your upkeep, if this
    /// permanent has a time counter on it, remove a time counter from it". It follows
    /// [`Ability::vanishing`], or opens a card's vanishing without a number, and
    /// [`Ability::vanishing_sacrifice`] follows it.
    pub const fn vanishing_upkeep() -> Ability {
        Ability::triggered(&YOUR_UPKEEP)
            .only_if(&HAS_TIME_COUNTER)
            .effect(&VANISHING_UPKEEP)
    }

    /// Vanishing's last trigger (CR 702.63a): "When the last time counter is removed from this
    /// permanent, sacrifice it." It follows [`Ability::vanishing_upkeep`]. Whatever removes the
    /// last counter, an upkeep or another effect, makes it trigger at once.
    pub const fn vanishing_sacrifice() -> Ability {
        Ability::triggered(&LAST_TIME_COUNTER).effect(&VANISHING_SACRIFICE)
    }

    /// Sunburst ([`Rewrite::Sunburst`]): "This permanent enters with a +1/+1 counter on it
    /// for each color of mana spent to cast it" if it enters as a creature, and with that
    /// many charge counters otherwise. Pentad Prism and Arcbound Wanderer have it.
    pub const fn sunburst() -> Ability {
        Ability::replacing(&SUNBURST)
    }

    /// Bloodthirst N ([CR 702.54a]): "Bloodthirst is a static ability. “Bloodthirst N” means
    /// “If an opponent was dealt damage this turn, this permanent enters with N +1/+1 counters
    /// on it.”" Stormblood Berserker, Bloodrage Vampire and Bloodlord of Vaasgoth have it. N
    /// runs from 0 to [`COUNTERS_MOST`].
    ///
    /// [CR 702.54a]: https://yawgatog.com/resources/magic-rules/#R70254a
    pub const fn bloodthirst(n: u8) -> Ability {
        assert!(n <= COUNTERS_MOST, "bloodthirst runs from 0 to 10");
        Ability::replacing(&BLOODTHIRST[n as usize]).only_if(&OPPONENT_DEALT_DAMAGE)
    }
}

/// The counter keyword whose replacement `replacement` is, by the address of its table entry,
/// with its N.
pub(crate) fn counter_keyword(replacement: &Replacement) -> Option<(CounterKeyword, u8)> {
    let index = |table: &[Replacement; ENTRIES]| {
        table
            .iter()
            .position(|entry| core::ptr::eq(entry, replacement))
            .and_then(|n| u8::try_from(n).ok())
    };
    if core::ptr::eq(replacement, &raw const SUNBURST) {
        return Some((CounterKeyword::Sunburst, 0));
    }
    [
        (CounterKeyword::Fading, &FADING),
        (CounterKeyword::Vanishing, &VANISHING),
        (CounterKeyword::Bloodthirst, &BLOODTHIRST),
    ]
    .into_iter()
    .find_map(|(keyword, table)| Some((keyword, index(table)?)))
}

/// A keyword of this file, as [`counter_keyword`] finds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CounterKeyword {
    Fading,
    Vanishing,
    Sunburst,
    Bloodthirst,
}
