//! Saddle and station: activated keyword abilities whose costs tap other creatures, and the
//! station symbol's "N+" abilities.

use super::{Ability, AbilityKind, Behavior, OfKind, Timing};
use crate::continuous::{LayerSpec, Modification};
use crate::cost::{Cost, CostAction, Measure};
use crate::counter::CounterKind;
use crate::effect::{Amount, Comparison, Condition, Effect, KeywordEffect, Objects};

/// Which keyword an activated ability with the cost shape of another's is
/// ([`OfKind::Keyword`]): saddle's cost is crew's, so only this tells them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ActivatedKeyword {
    Saddle,
    Station,
}

/// Station's counters, the kind its symbol counts (see CR 702.184a).
const CHARGE: CounterKind = CounterKind::Charge;

/// Saddle's effect (CR 702.171a): "This permanent becomes saddled until end of turn."
static BECOME_SADDLED: Effect = Effect::Keyword(&KeywordEffect::BecomeSaddled(Objects::This));

/// Station's effect (CR 702.184a): "Put a number of charge counters on this permanent equal to
/// the tapped creature's power."
static STATION_COUNTERS: Effect = Effect::AddCounters {
    objects: Objects::This,
    kind: CHARGE,
    count: Amount::Power(Objects::Paid(CostAction::Tap)),
};

impl Ability {
    /// Saddle N ([CR 702.171a]): "'Saddle N' means 'Tap any number of other untapped
    /// creatures you control with total power N or greater: This permanent becomes saddled
    /// until end of turn. Activate only as a sorcery.'" Caustic Bronco, Guardian Sunmare,
    /// Fortune, Loyal Steed.
    ///
    /// [CR 702.171a]: https://yawgatog.com/resources/magic-rules/#R702171a
    pub const fn saddle(n: u8) -> Ability {
        Ability {
            of_kind: OfKind::Keyword(ActivatedKeyword::Saddle),
            ..Ability::activated(Cost::saddle(n))
                .as_a_sorcery()
                .effect(&BECOME_SADDLED)
        }
    }

    /// Station ([CR 702.184a]): "'Station' means 'Tap another untapped creature you control:
    /// Put a number of charge counters on this permanent equal to the tapped creature's power.
    /// Activate only as a sorcery.'" Warmaker Gunship, Galvanizing Sawship, Evendo, Waking
    /// Haven.
    ///
    /// [CR 702.184a]: https://yawgatog.com/resources/magic-rules/#R702184a
    pub const fn station() -> Ability {
        Ability {
            of_kind: OfKind::Keyword(ActivatedKeyword::Station),
            ..Ability::activated(Cost::station())
                .as_a_sorcery()
                .effect(&STATION_COUNTERS)
        }
    }

    /// Whether this is a saddle or station ability, in one comparison.
    #[inline]
    pub const fn taps_for_keyword(&self) -> bool {
        matches!(self.of_kind, OfKind::Keyword(_))
    }

    /// The N of a saddle ability ([`Ability::saddle`]).
    pub fn saddle_value(&self) -> Option<u8> {
        if !matches!(self.of_kind, OfKind::Keyword(ActivatedKeyword::Saddle)) {
            return None;
        }
        match self.cost().measure() {
            Some(Measure::TotalPower(n)) => Some(n),
            _ => None,
        }
    }

    /// Whether this is a station ability ([`Ability::station`]).
    pub fn is_station(&self) -> bool {
        matches!(self.of_kind, OfKind::Keyword(ActivatedKeyword::Station))
            && self.kind() == AbilityKind::Activated
            && self.timing() == Timing::Sorcery
            && matches!(self.body(), Behavior::Data(Effect::AddCounters { .. }))
    }
}

impl LayerSpec {
    /// A station symbol "N+" followed by its abilities and its power and toughness
    /// ([CR 722.2a]): as long as the permanent has N or more charge counters on it, it has
    /// those abilities and is a creature with that base power and toughness in addition to its
    /// other types. A symbol with no P/T ([CR 722.2b]) only grants its abilities. The
    /// modifications are the ones it gives:
    /// [`Modification::AddTypes`] of creature and [`Modification::SetBasePt`] of fixed
    /// amounts where it has a P/T, then the keywords it adds and the abilities it grants.
    ///
    /// [CR 722.2a]: https://yawgatog.com/resources/magic-rules/#R7222a
    /// [CR 722.2b]: https://yawgatog.com/resources/magic-rules/#R7222b
    pub const fn stationed<const N: u8>(modifications: &'static [Modification]) -> LayerSpec {
        LayerSpec {
            affected: Objects::This,
            condition: Some(Condition::Compare(
                Amount::Counters(Objects::This, CHARGE),
                Comparison::AtLeast,
                Amount::Fixed(N),
            )),
            modifications,
        }
    }

    /// The N of a station symbol ([`LayerSpec::stationed`]).
    pub fn station_threshold(&self) -> Option<u8> {
        if let (
            Objects::This,
            Some(Condition::Compare(
                Amount::Counters(Objects::This, CHARGE),
                Comparison::AtLeast,
                Amount::Fixed(n),
            )),
        ) = (self.affected, self.condition)
        {
            Some(n)
        } else {
            None
        }
    }
}
