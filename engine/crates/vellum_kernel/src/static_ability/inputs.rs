//! Layer inputs that static abilities and state triggers read besides the battlefield's own
//! changes ([`Inputs`]).
//!
//! Implements: none. Classifies which non-battlefield changes mark the layer results stale.

use vellum_card::{
    Ability, AbilityKind, Amount, CounterKind, Face, LentFrom, Modification, Objects,
};

use crate::layout::Layout;
use crate::state::State;
use crate::table::GameTable;

use super::condition::inputs_read;
use super::mentions::{mentions_counter, mentions_tapped};
use super::{GraveyardScope, reads_counters, state_condition};

/// What a face's static abilities read as the layers apply that no layer writes, one bit
/// each: the layer results are stale when one of these changes while a permanent on the
/// battlefield reads it. The battlefield's own changes (what is on it, its faces, its
/// statuses and the effects that apply) mark the results stale whatever the permanents read.
/// The card table holds a set for each face ([`crate::table::FaceFacts::inputs`]), and the
/// recompute stores the union of those of the permanents on the battlefield.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Inputs(u8);

impl Inputs {
    /// Nothing.
    pub const NONE: Inputs = Inputs(0);
    /// The counters of some kind on the permanent with the ability, which an "as long as"
    /// compares ([`super::reads_counters`] says which kinds), or a keyword counter
    /// that grants its ability in layer 6.
    pub const COUNTERS: Inputs = Inputs(1);
    /// The cards in graveyards, which an amount counts
    /// ([`vellum_card::Amount::CardTypesAmong`]) or a lending ability reads
    /// ([`LentFrom::Graveyards`]).
    pub const GRAVEYARDS: Inputs = Inputs(2);
    /// Whether a permanent is tapped, which a filter or an "as long as" asks
    /// ([`vellum_card::Filter::Tapped`]): "untapped creatures you control get +0/+2".
    pub const TAPPED: Inputs = Inputs(4);
    /// A player's life total, which an "as long as" compares ([`vellum_card::Amount::Life`]):
    /// "as long as an opponent has 10 or less life".
    pub const LIFE: Inputs = Inputs(8);
    /// The number of cards in the controller's hand.
    pub const HAND: Inputs = Inputs(16);
    /// The cards exiled with a permanent (linked exile, [`LentFrom::ExiledWithThis`]).
    pub const LINKED: Inputs = Inputs(32);
    /// Whether any permanent has a counter of some kind, which a filter asks
    /// ([`vellum_card::Filter::WithCounter`]): "creatures you control with +1/+1 counters on them
    /// have ...".
    pub const ANY_COUNTERS: Inputs = Inputs(64);
    /// Whose turn it is, which an "as long as" asks ([`vellum_card::Condition::TurnOf`]):
    /// "during your turn, this is a 3/4 Ninja creature".
    pub const TURN: Inputs = Inputs(128);

    /// Both sets' inputs.
    #[inline]
    #[must_use]
    pub const fn union(self, other: Inputs) -> Inputs {
        Inputs(self.0 | other.0)
    }

    /// Whether every input of `other` is in this set.
    #[inline]
    pub const fn contains(self, other: Inputs) -> bool {
        self.0 & other.0 == other.0
    }

    /// What the static abilities of `face` read that no layer writes, with what the
    /// conditions of its state triggers read ([`state_condition`]): a state trigger whose
    /// condition is [`super::watched`] is matched only after the layer results were stored,
    /// so a change in what it reads must mark them stale as a change in an "as long as" does.
    pub fn of(face: &Face) -> Inputs {
        let mut inputs = Inputs::NONE;
        for spec in face
            .abilities
            .iter()
            .filter_map(vellum_card::Ability::layer)
        {
            if let Some(condition) = &spec.condition {
                inputs = inputs.union(inputs_read(condition));
            }
            let graveyards = spec.modifications.iter().any(|m| {
                m.pt_amounts().is_some_and(|(power, toughness)| {
                    reads_graveyards(power) || toughness.is_some_and(reads_graveyards)
                }) || matches!(
                    m,
                    Modification::Lend(lent) if matches!(lent.from, LentFrom::Graveyards(_))
                )
            });
            if graveyards {
                inputs = inputs.union(Inputs::GRAVEYARDS);
            }
            if counts_own_counters(spec, None) {
                inputs = inputs.union(Inputs::COUNTERS);
            }
            if spec.modifications.iter().any(|m| {
                matches!(
                    m,
                    Modification::Lend(lent) if matches!(lent.from, LentFrom::ExiledWithThis(_))
                )
            }) {
                inputs = inputs.union(Inputs::LINKED);
            }
            if affected_mentions(spec.affected, mentions_tapped) {
                inputs = inputs.union(Inputs::TAPPED);
            }
            if affected_mentions(spec.affected, mentions_counter) {
                inputs = inputs.union(Inputs::ANY_COUNTERS);
            }
        }
        for ability in face.abilities {
            if let Some(condition) =
                player_rule_condition(ability).or_else(|| state_condition(ability))
            {
                inputs = inputs.union(inputs_read(condition));
            }
        }
        inputs
    }
}

/// Conditions for rules checked after the layers (see CR 613.11). The conditions of a
/// permanent's own rules are read when applying those rules, without caching their result.
fn player_rule_condition(ability: &Ability) -> Option<&'static vellum_card::Condition> {
    let condition = ability.condition()?;
    let (AbilityKind::Static, Some(rule)) = (ability.kind(), ability.rule()) else {
        return None;
    };
    crate::rule_changes::RuleKind::of(rule)
        .is_ok_and(crate::rule_changes::RuleKind::of_players)
        .then_some(condition)
}

/// Whether `affected`'s filter satisfies `mentions`.
fn affected_mentions(affected: Objects, mentions: fn(vellum_card::Filter) -> bool) -> bool {
    matches!(
        affected,
        Objects::All { filter, .. } | Objects::Everywhere(filter) if mentions(filter)
    ) || matches!(
        affected,
        Objects::Other(&Objects::All { filter, .. }) if mentions(filter)
    )
}

/// Whether the layers' reading of `amount` counts cards in graveyards.
/// Whether a part of `spec` changes power and toughness by the counters on the permanent with
/// the ability ([`Amount::Counters`] of [`Objects::This`]), of `kind` or of any kind for none:
/// "equipped creature gets +1/+1 for each +1/+1 counter on this Equipment".
fn counts_own_counters(spec: &vellum_card::LayerSpec, kind: Option<CounterKind>) -> bool {
    fn counts(amount: &Amount, kind: Option<CounterKind>) -> bool {
        match *amount {
            Amount::Counters(Objects::This, k) => kind.is_none_or(|kind| kind == k),
            Amount::Times(_, amount)
            | Amount::Plus(_, amount)
            | Amount::DividedBy { of: amount, .. }
            | Amount::Half { of: amount, .. } => counts(amount, kind),
            Amount::Fixed(_)
            | Amount::X
            | Amount::ThatMany
            | Amount::Carried
            | Amount::ThoseOf(_)
            | Amount::Count(_)
            | Amount::CardTypesAmong(_)
            | Amount::Power(_)
            | Amount::Toughness(_)
            | Amount::ManaValue(_)
            | Amount::Counters(..)
            | Amount::Life(_)
            | Amount::Most(..)
            | Amount::SpellsCast(_)
            | Amount::SpellsCastThisGame(_)
            | Amount::Speed(_)
            | Amount::CardsDrawn(_)
            | Amount::SpellsCastBefore
            | Amount::PlayerCounters(..)
            | Amount::PlayersWho(..)
            | Amount::Devotion { .. }
            | Amount::If { .. }
            | Amount::ColorsSpent
            | Amount::ManaSpent(_)
            | Amount::TimesReplicated
            | Amount::TimesKicked
            | Amount::DifferentPowers(_)
            | Amount::Party(_)
            | Amount::Devoured(_)
            | Amount::Fewest(..) => false,
        }
    }
    spec.modifications.iter().any(|m| {
        m.pt_amounts().is_some_and(|(power, toughness)| {
            counts(power, kind) || toughness.is_some_and(|t| counts(t, kind))
        })
    })
}

fn reads_graveyards(amount: &Amount) -> bool {
    match amount {
        Amount::Count(objects) | Amount::CardTypesAmong(objects) => {
            GraveyardScope::of(objects).is_some()
        }
        Amount::Times(_, amount)
        | Amount::Plus(_, amount)
        | Amount::DividedBy { of: amount, .. }
        | Amount::Half { of: amount, .. } => reads_graveyards(amount),
        Amount::Fixed(_)
        | Amount::X
        | Amount::ThatMany
        | Amount::Carried
        | Amount::ThoseOf(_)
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
        | Amount::ManaSpent(_)
        | Amount::DifferentPowers(_)
        | Amount::Party(_) => false,
    }
}

impl<L: Layout> State<L> {
    /// Whether a change in the number of `kind` counters on the object in `slot` can change
    /// a layer result, so that the counter mutators mark the results stale
    /// ([`State::add_counters`]). Only +1/+1 and -1/-1 counters modify power and toughness
    /// (see [CR 613.4c]): "Effects and counters that modify power and/or toughness ... are
    /// applied". Keyword counters add abilities in layer 6 (see CR 613.1f). Other counters
    /// matter when an ability filters by counters ([`Inputs::ANY_COUNTERS`]), or when their
    /// own permanent has an "as long as" that compares their kind, or a change by an amount
    /// that counts them ([`Inputs::COUNTERS`]).
    ///
    /// A state trigger's condition that compares the kind counts as such an "as long as"
    /// ([`super::watched`]).
    ///
    /// [CR 613.4c]: https://yawgatog.com/resources/magic-rules/#R6134c
    #[inline]
    pub fn layers_read_counters(&self, t: &GameTable, slot: L::Slot, kind: CounterKind) -> bool {
        matches!(kind, CounterKind::PlusOne | CounterKind::MinusOne)
            || !self.object(slot).on_battlefield()
            || self.layer_inputs.contains(Inputs::ANY_COUNTERS)
            || (self.layer_inputs.contains(Inputs::COUNTERS)
                && ((t.can(crate::table::Capability::KeywordCounters)
                    && kind.keywords() != vellum_card::Keywords::NONE)
                    || self.definition(slot).face(t).abilities.iter().any(|a| {
                        a.layer()
                            .and_then(|spec| spec.condition.as_ref())
                            .or_else(|| player_rule_condition(a))
                            .or_else(|| state_condition(a))
                            .is_some_and(|condition| reads_counters(condition, kind))
                            || a.layer()
                                .is_some_and(|spec| counts_own_counters(spec, Some(kind)))
                    })))
    }

    /// Whether a card moving into or out of a graveyard can change a layer result: whether
    /// a permanent on the battlefield counts the cards in graveyards
    /// ([`Inputs::GRAVEYARDS`]).
    #[inline]
    pub(crate) fn layers_read_graveyards(&self) -> bool {
        self.layer_inputs.contains(Inputs::GRAVEYARDS)
    }

    /// Whether a card moving into or out of a hand can change a layer result.
    pub(crate) fn layers_read_hands(&self) -> bool {
        self.layer_inputs.contains(Inputs::HAND)
    }

    /// Whether a card joining or leaving the cards exiled with a permanent can change a layer
    /// result ([`Inputs::LINKED`]).
    #[inline]
    pub(crate) fn layers_read_linked(&self) -> bool {
        self.layer_inputs.contains(Inputs::LINKED)
    }
}
