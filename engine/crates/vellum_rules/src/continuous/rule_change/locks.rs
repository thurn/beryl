//! Rule changes that stop activating abilities: "Activated abilities of sources with the chosen
//! name can't be activated unless they're mana abilities." and "Activated abilities of
//! artifacts can't be activated."
//!
//! Implements: none. Reads rule changes after continuous effects have applied.

use vellum_card::{AbilitySources, Filter, Governed, Players, Words};

use super::{maker_of, named, player_rules_of};
use crate::bitboard::Bitboard;
use crate::card::Types;
use crate::filter::{self, Evaluate};
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{Derived, RuleKind, Rules, State, Zone};
use crate::table::{Capability, GameTable};

/// The rule changes in force that keep `player` from activating the activated abilities of
/// some sources, as "Activated abilities of sources with the chosen name can't be activated
/// unless they're mana abilities." and "Activated abilities of artifacts can't be activated."
/// do (see [CR 602.5]): "A player can't begin to activate an ability that's prohibited from
/// being activated." A prohibition beats a permission (see [CR 101.2]): "When a rule or effect
/// allows or directs something to happen, and another effect states that it can't happen, the
/// "can't" effect takes precedence." While none is in force, one AND and nothing else to ask;
/// while one is, [`unprohibited`] says which sources it stops.
///
/// [CR 602.5]: https://yawgatog.com/resources/magic-rules/#R6025
/// [CR 101.2]: https://yawgatog.com/resources/magic-rules/#R1012
#[inline]
pub(crate) fn prohibitions<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> Rules {
    // The table's set first: in a game whose cards make no such change, the state is not read.
    let of_kind = t.rules_prohibiting_activation();
    if of_kind.is_empty() {
        return Rules::NONE;
    }
    s.rules_for(player).common(of_kind)
}

/// Of `objects`, those whose activated abilities other than mana abilities `player` may
/// activate as far as `rules` ([`prohibitions`]) say: a source with a prohibited name, wherever
/// it is, and a permanent a filter accepts are left out.
#[cold]
#[inline(never)]
pub(crate) fn unprohibited<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    rules: Rules,
    player: Seat,
    objects: Bitboard<L::Slot>,
) -> Bitboard<L::Slot> {
    if objects.is_empty() {
        return objects;
    }
    let mut allowed = objects;
    let named = rules.common(t.rules_of(RuleKind::CantActivateNamed));
    if !named.is_empty() {
        allowed = named::unnamed(s, t, named, player, allowed);
    }
    let filtered = rules.common(
        t.rules_of(RuleKind::CantActivateFiltered)
            .union(t.rules_of(RuleKind::CantActivateMana)),
    );
    if !filtered.is_empty() {
        let permanents = allowed & s.in_zone(Zone::Battlefield);
        let lock = lock(s, t, filtered, player);
        allowed &= !permanents.filter(|slot| lock.stops(slot, s.derived(slot)));
    }
    allowed
}

/// What the rule changes that stop activating the abilities of the permanents a filter accepts
/// stop for one player: the permanents of some card types, and others found one by one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lock<L: Layout> {
    /// Each permanent with one of these card types, after continuous effects.
    types: Types,
    /// And each of these permanents.
    slots: Bitboard<L::Slot>,
}

impl<L: Layout> Lock<L> {
    pub(crate) const NONE: Self = Self {
        types: Types::NONE,
        slots: Bitboard::EMPTY,
    };

    /// Puts bitmap restrictions into an existing set of exclusions.
    pub(crate) fn excluding(self, excluded: Bitboard<L::Slot>) -> Self {
        Self {
            slots: self.slots | excluded,
            ..self
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.types == Types::NONE && self.slots.is_empty()
    }

    /// The locked types when no individually matched permanent needs to be checked.
    #[inline]
    pub(crate) fn only_types(&self) -> Option<Types> {
        self.slots.is_empty().then_some(self.types)
    }

    /// Whether it stops the permanent in `slot`, whose derived characteristics are `d`.
    #[inline]
    pub(crate) fn stops(&self, slot: L::Slot, d: &Derived<L>) -> bool {
        d.types.intersects(self.types) || self.slots.contains(slot)
    }
}

/// Restrictions on the permanents whose mana abilities `player` can't activate, as "Activated abilities of
/// artifacts can't be activated." stops those of artifacts (see [CR 602.5], see [CR 605.3a]): "A
/// player may activate an activated mana ability whenever they have priority, whenever they are
/// casting a spell or activating an ability that requires a mana payment, or whenever a rule or
/// effect asks for a mana payment". Every search for mana sources asks this once, and in a game
/// whose cards stop no mana ability it is one test of its capabilities ([`Capability::ManaLocks`]).
///
/// [CR 602.5]: https://yawgatog.com/resources/magic-rules/#R6025
/// [CR 605.3a]: https://yawgatog.com/resources/magic-rules/#R6053a
#[inline]
pub(crate) fn mana_locked<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> Lock<L> {
    if !t.can(Capability::ManaLocks) {
        return Lock::NONE;
    }
    mana_locked_now(s, t, player)
}

/// [`mana_locked`] in a game whose cards stop some mana abilities. Out of line.
#[cold]
#[inline(never)]
fn mana_locked_now<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> Lock<L> {
    let in_force = s
        .rules_for(player)
        .common(t.rules_of(RuleKind::CantActivateMana));
    if in_force.is_empty() {
        return Lock::NONE;
    }
    if let Some(types) = simple_lock_types(t, in_force) {
        Lock {
            types,
            slots: Bitboard::EMPTY,
        }
    } else {
        lock(s, t, in_force, player)
    }
}

/// The locked card types when every rule in force stops some card types for each player.
#[inline]
pub(crate) fn simple_lock_types(t: &GameTable, rules: Rules) -> Option<Types> {
    rules
        .without(t.rules_locking_types())
        .is_empty()
        .then(|| types_of(t, rules))
}

/// The card types the rule changes `rules`, each of [`GameTable::rules_locking_types`], stop
/// the abilities of.
#[inline]
fn types_of(t: &GameTable, rules: Rules) -> Types {
    rules
        .iter()
        .fold(Types::NONE, |types, id| types.union(t.locked_types(id)))
}

/// What the rule changes `rules`, each about the permanents a filter accepts, keep `player` from
/// activating the activated abilities of. Each permanent that makes one of them reads
/// its filter for its own controller and through its own words (see [CR 109.5]): "For a static
/// ability, this is the current controller of the object it's on." The filter is read of each
/// permanent's characteristics after continuous effects, so an artifact made a creature is both
/// (see [CR 109.2]): "If a spell or ability uses a description of an object that includes a card
/// type or subtype, but doesn't refer to a specific zone or include the word 'card,' 'spell,'
/// 'source,' or 'scheme,' it means a permanent of that card type or subtype on the battlefield."
/// A permanent that has lost the ability that makes a change makes none (see [CR 613.1f]).
///
/// [CR 109.5]: https://yawgatog.com/resources/magic-rules/#R1095
/// [CR 109.2]: https://yawgatog.com/resources/magic-rules/#R1092
/// [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
///
/// A rule change for each player whose filter reads neither its maker's controller nor its
/// words is the same whichever permanent makes it, and the layers put it in force for `player`
/// only while one with the ability does ([`State::rules_for`]), so its filter is read once,
/// with no search for its makers. Most are of that kind, as "Activated abilities of artifacts
/// can't be activated." is, and most of those name card types alone, which the lock keeps as
/// types.
#[cold]
#[inline(never)]
fn lock<L: Layout>(s: &State<L>, t: &GameTable, rules: Rules, player: Seat) -> Lock<L> {
    let of_types = rules.common(t.rules_locking_types());
    let mut out = Lock {
        types: types_of(t, of_types),
        slots: Bitboard::EMPTY,
    };
    let mut of_makers = Rules::NONE;
    for id in rules.without(of_types).iter() {
        let rule = t.rule(id);
        let Governed::ActivateAbilities {
            sources: AbilitySources::Matching(sources),
            ..
        } = rule.what
        else {
            continue;
        };
        if !matches!(rule.players, Players::EachPlayer) || reads_its_maker(sources) {
            of_makers = of_makers.with(id);
        } else if let Filter::Types(types) = sources {
            out.types = out.types.union(types);
        } else {
            out.slots |= matching(s, t, sources, player, &Words::NONE);
        }
    }
    if !of_makers.is_empty() {
        out.slots |= locked_by_makers(s, t, of_makers, player);
    }
    out
}

/// [`lock`] for rule changes whose filters are read for each permanent that makes them.
fn locked_by_makers<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    rules: Rules,
    player: Seat,
) -> Bitboard<L::Slot> {
    let lost = s.any_abilities_lost();
    let mut out = Bitboard::EMPTY;
    for (maker, d) in s.permanents_with_derived() {
        for id in player_rules_of(s, t, maker).common(rules).iter() {
            let rule = t.rule(id);
            let Governed::ActivateAbilities {
                sources: AbilitySources::Matching(sources),
                ..
            } = rule.what
            else {
                continue;
            };
            let applies = matches!(rule.players, Players::EachPlayer)
                || filter::is_for(&rule.players, player, d.controller);
            if applies && (!lost || maker_of(s, t, maker, id).is_some()) {
                out |= matching(s, t, sources, d.controller, &s.words_of(maker));
            }
        }
    }
    out
}

/// The permanents `sources` accepts, read for `you` through `words`.
fn matching<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    sources: Filter,
    you: Seat,
    words: &Words,
) -> Bitboard<L::Slot> {
    sources.select(s, t, s.in_zone(Zone::Battlefield), you, words)
}

/// Whether `filter` reads the controller or the words of the permanent that makes the rule
/// change it is part of: "you" and the color words and subtypes a text change can change.
fn reads_its_maker(filter: Filter) -> bool {
    match filter {
        Filter::Whose(_) | Filter::Owned(_) | Filter::SubtypeWord(_) | Filter::ColorWords(_) => {
            true
        }
        Filter::Not(filter) => reads_its_maker(*filter),
        Filter::All(filters) | Filter::AnyOf(filters) => {
            filters.iter().any(|&filter| reads_its_maker(filter))
        }
        Filter::Any
        | Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::Keywords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Tapped
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Token
        | Filter::Commander
        | Filter::Named(_)
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::ManaValueAtMost(_)
        | Filter::PowerAtMost(_)
        | Filter::PowerAtLeast(_)
        | Filter::ToughnessAtMost(_)
        | Filter::ManaValueAtMostX
        | Filter::ManaValueAtMostPower
        | Filter::PowerLessThanThis
        | Filter::Renowned
        | Filter::Unpaired
        | Filter::RingBearer(_)
        | Filter::FaceDown
        | Filter::Saddled
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::ManaCostIs(_)
        | Filter::InZone(_)
        | Filter::Attacking
        | Filter::Unblocked => false,
    }
}
