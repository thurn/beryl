//! Keyword abilities that are special actions taken from the hand, which don't use the stack
//! ([CR 116.2](https://yawgatog.com/resources/magic-rules/#R1162)): "There are twelve special
//! actions". Plot, foretell and suspend each exile their card from its owner's hand, plotted,
//! face down or with time counters.
//!
//! Each is an activated ability with [`OfKind::SpecialAction`] that works in the hand, so the
//! scan that offers cycling offers it. Once its cost is paid its effect happens at once and
//! its player keeps priority.
//!
//! Suspend is three abilities, written as consecutive abilities from separate builders, as
//! vanishing is. The first says the keyword line with its reminder text, and the renderer says
//! nothing of the two triggered abilities that follow it. Each N has its own entry in a static
//! table, because a `const fn` cannot make a static from its argument; the renderer recognizes
//! suspend by the address of its table entry, and reads N from the entry's index.

use crate::Ability;
use crate::characteristics::{Keywords, Types};
use crate::continuous::{Duration, Modification};
use crate::cost::Cost;
use crate::counter::CounterKind;
use crate::effect::build::{
    add_counters, exile, if_then, may_cast_free, modify, permit_cast, sequence,
};
use crate::effect::{
    Amount, CastTerms, Comparison, Condition, Effect, KeywordEffect, Objects, Players,
};
use crate::filter::Filter;
use crate::ids::{Zone, ZoneSet};
use crate::mana::{ManaCost, mana};
use crate::trigger::{Subject, Trigger, TriggerEvent};

use super::super::{Behavior, OfKind, Timing};
use super::YOUR_UPKEEP;

/// What plotting does: the card is exiled, and while it stays there its owner may cast it on a
/// later turn as a plotted card ([`CastTerms::PLOTTED`]).
static PLOT_EFFECT: Effect = sequence(&[
    exile(Objects::This),
    permit_cast(
        Players::You,
        Objects::Those,
        Duration::Indefinite,
        CastTerms::PLOTTED,
    ),
]);

/// What foretelling does: the card is exiled face down, and while it stays there its owner may
/// cast it on a later turn for its foretell cost ([`CastTerms::FORETOLD`]).
static FORETELL_EFFECT: Effect = sequence(&[
    Effect::Keyword(&KeywordEffect::ExileFaceDown(Objects::This)),
    permit_cast(
        Players::You,
        Objects::Those,
        Duration::Indefinite,
        CastTerms::FORETOLD,
    ),
]);

/// What foretelling costs ([CR 116.2h]): "A player who has a card with foretell in their hand
/// may pay {2} and exile that card face down."
///
/// [CR 116.2h]: https://yawgatog.com/resources/magic-rules/#R1162h
const FORETELL_COST: ManaCost = mana("{2}");

/// The most time counters suspend puts on a card: Greater Gargadon's ten.
pub const SUSPEND_MOST: u8 = 10;

const SUSPENDS: usize = SUSPEND_MOST as usize + 1;

/// What suspending does, as two instructions, by N: the card is exiled, then it gets N time
/// counters ([CR 702.62a]): "you may pay [cost] and exile it with N time counters on it."
///
/// [CR 702.62a]: https://yawgatog.com/resources/magic-rules/#R70262a
static SUSPEND_STEPS: [[Effect; 2]; SUSPENDS] = {
    let mut steps = [[Effect::NOTHING, Effect::NOTHING]; SUSPENDS];
    let mut n: u8 = 0;
    while n <= SUSPEND_MOST {
        steps[n as usize] = [
            exile(Objects::This),
            add_counters(Objects::Those, CounterKind::Time, n),
        ];
        n += 1;
    }
    steps
};

/// [`SUSPEND_STEPS`] as one effect each, by N.
pub(crate) static SUSPEND_EFFECTS: [Effect; SUSPENDS] = {
    let mut effects = [Effect::NOTHING; SUSPENDS];
    let mut n = 0;
    while n < SUSPENDS {
        effects[n] = sequence(&SUSPEND_STEPS[n]);
        n += 1;
    }
    effects
};

/// Suspend's "if this card is suspended": it has a time counter on it, and the ability works
/// only in exile ([CR 702.62b]): "A card is “suspended” if it's in the exile zone, has suspend,
/// and has a time counter on it."
///
/// [CR 702.62b]: https://yawgatog.com/resources/magic-rules/#R70262b
static HAS_TIME_COUNTER: Condition = Condition::Compare(
    Amount::Counters(Objects::This, CounterKind::Time),
    Comparison::AtLeast,
    Amount::Fixed(1),
);

/// Suspend's upkeep effect: "remove a time counter from it".
pub(crate) static SUSPEND_UPKEEP_EFFECT: Effect = Effect::RemoveCounters {
    objects: Objects::This,
    kind: CounterKind::Time,
    count: Amount::Fixed(1),
};

/// Suspend's "When the last time counter is removed from this card".
const LAST_TIME_COUNTER: Trigger = Trigger::of(
    TriggerEvent::LastCounterRemoved(CounterKind::Time),
    Subject::This,
);

/// Suspend's last effect: "you may play it without paying its mana cost if able. ... If you cast
/// a creature spell this way, it gains haste until you lose control of the spell or the
/// permanent it becomes."
pub(crate) static SUSPEND_CAST_EFFECT: Effect = sequence(&[
    may_cast_free(Players::You, Objects::This),
    if_then(
        Condition::All(&[
            Condition::Did,
            Condition::Is(Objects::Those, Filter::Types(Types::CREATURE)),
        ]),
        &modify(
            Objects::Those,
            &[Modification::AddKeywords(Keywords::HASTE)],
            Duration::WhileControlled,
        ),
    ),
]);

/// Suspend's upkeep trigger ([CR 702.62a]): "At the beginning of your upkeep, if this card is
/// suspended, remove a time counter from it". It follows [`Ability::suspend`] in the face's
/// list, and [`SUSPEND_CAST`] follows it.
///
/// [CR 702.62a]: https://yawgatog.com/resources/magic-rules/#R70262a
pub const SUSPEND_UPKEEP: Ability = Ability::triggered(&YOUR_UPKEEP)
    .in_zones(ZoneSet::of(Zone::Exile))
    .only_if(&HAS_TIME_COUNTER)
    .effect(&SUSPEND_UPKEEP_EFFECT);

/// Suspend's last trigger ([CR 702.62a]): "When the last time counter is removed from this card,
/// if it's exiled, you may play it without paying its mana cost if able. If you don't, it
/// remains exiled. If you cast a creature spell this way, it gains haste until you lose control
/// of the spell or the permanent it becomes." It works only in exile, and whatever removes the
/// last counter, an upkeep or another effect, makes it trigger. It follows [`SUSPEND_UPKEEP`].
///
/// [CR 702.62a]: https://yawgatog.com/resources/magic-rules/#R70262a
pub const SUSPEND_CAST: Ability = Ability::triggered(&LAST_TIME_COUNTER)
    .in_zones(ZoneSet::of(Zone::Exile))
    .effect(&SUSPEND_CAST_EFFECT);

impl Ability {
    /// "Plot [cost]" ([CR 702.170a]): "Any time you have priority during your main phase while
    /// the stack is empty, you may exile this card from your hand and pay [cost]. It becomes a
    /// plotted card." Highway Robbery, Stingerback Terror, Fblthp, Lostest Mascot.
    ///
    /// [CR 702.170a]: https://yawgatog.com/resources/magic-rules/#R702170a
    pub const fn plot(cost: ManaCost) -> Ability {
        Self::special_action(Cost::mana(cost), &PLOT_EFFECT).as_a_sorcery()
    }

    /// Foretell's special action ([CR 702.143a]): "Foretell is a keyword that functions while
    /// the card with foretell is in a player's hand. Any time a player has priority during their
    /// turn, that player may pay {2} and exile a card with foretell from their hand face down."
    /// The face also lists [`crate::CastingOption::Foretell`], the cost the foretold card is
    /// cast for. Saw It Coming, Doomskar, Behold the Multitude.
    ///
    /// [CR 702.143a]: https://yawgatog.com/resources/magic-rules/#R702143a
    pub const fn foretell() -> Ability {
        Self::special_action(Cost::mana(FORETELL_COST), &FORETELL_EFFECT).during_your_turn()
    }

    /// Suspend N's special action ([CR 702.62a]): "If you could begin to cast this card by
    /// putting it onto the stack from your hand, you may pay [cost] and exile it with N time
    /// counters on it. This action doesn’t use the stack". The face lists [`SUSPEND_UPKEEP`] and
    /// [`SUSPEND_CAST`] right after it. Rift Bolt, Ancestral Vision, Lotus Bloom, Living End.
    /// N runs from 1 to [`SUSPEND_MOST`]; another N fails to build.
    ///
    /// [CR 702.62a]: https://yawgatog.com/resources/magic-rules/#R70262a
    pub const fn suspend(time: u8, cost: ManaCost) -> Ability {
        assert!(
            time >= 1 && time <= SUSPEND_MOST,
            "suspend runs from 1 to 10"
        );
        Ability {
            timing: Timing::AsCastable,
            ..Self::special_action(Cost::mana(cost), &SUSPEND_EFFECTS[time as usize])
        }
    }

    const fn special_action(cost: Cost, effect: &'static Effect) -> Ability {
        Ability {
            of_kind: OfKind::SpecialAction,
            ..Ability::activated(cost)
                .in_zones(ZoneSet::of(Zone::Hand))
                .effect(effect)
        }
    }

    /// Whether this ability is a special action from the hand: plot, foretell or suspend
    /// ([`OfKind::SpecialAction`]).
    pub const fn is_special_action(&self) -> bool {
        matches!(self.of_kind, OfKind::SpecialAction)
    }

    /// Whether this ability is foretell's special action ([`Ability::foretell`]), which the
    /// face's [`crate::CastingOption::Foretell`] line says.
    pub fn is_foretell(&self) -> bool {
        self.is_special_action()
            && matches!(self.body(), Behavior::Data(effect) if std::ptr::eq(effect, &raw const FORETELL_EFFECT))
    }

    /// The N of suspend's special action ([`Ability::suspend`]), if this ability is one.
    pub fn suspend_time(&self) -> Option<u8> {
        if !self.is_special_action() {
            return None;
        }
        let Behavior::Data(effect) = self.body() else {
            return None;
        };
        SUSPEND_EFFECTS
            .iter()
            .position(|entry| std::ptr::eq(entry, effect))
            .and_then(|n| u8::try_from(n).ok())
    }

    /// Whether this ability is one of the two triggered abilities that follow suspend's special
    /// action ([`SUSPEND_UPKEEP`], [`SUSPEND_CAST`]), which its keyword line says.
    pub fn is_suspend_trigger(&self) -> bool {
        matches!(self.body(), Behavior::Data(effect)
            if std::ptr::eq(effect, &raw const SUSPEND_UPKEEP_EFFECT)
                || std::ptr::eq(effect, &raw const SUSPEND_CAST_EFFECT))
    }

    /// Whether this ability is plot's special action ([`Ability::plot`]).
    pub fn is_plot(&self) -> bool {
        self.is_special_action()
            && matches!(self.body(), Behavior::Data(effect) if std::ptr::eq(effect, &raw const PLOT_EFFECT))
    }
}
