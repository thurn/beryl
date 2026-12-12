//! Which conditions static abilities can use, what they read, and how to evaluate them.
//! State triggers use the same dependency tracking when the layers watch their conditions.
//!
//! Implements: none. Validates and reads static ability and state trigger conditions.

use vellum_card::{
    Amount, Colors, Comparison, Condition, CounterKind, Filter, Objects, Players, TriggerEvent,
    Zone,
};

use crate::layout::Layout;
use crate::player_set::PlayerSet;
use crate::state::State;

use super::mentions::{mentions_counter, mentions_tapped};
use super::{GraveyardScope, Inputs, LayerResults, read_by_the_layers};

/// The condition of `ability`'s trigger, if it is a state trigger (see CR 603.8).
pub fn state_condition(ability: &vellum_card::Ability) -> Option<&'static Condition> {
    let TriggerEvent::State(condition) = ability.trigger()?.event else {
        return None;
    };
    Some(condition)
}

/// Whether a change in whether `condition` holds always marks the layer results stale, so
/// that a state trigger with it needs to be matched only after they were stored
/// (`vellum_rules`' `match_states`): a comparison of amounts as a static ability's "as long
/// as" reads them (`counted`), whose inputs the layers watch ([`Inputs::of`]), or a
/// combination of such comparisons. Each variant is placed here, so a new one must be.
pub fn watched(condition: &Condition) -> bool {
    match condition {
        Condition::Compare(left, _, right) => counted(left).is_some() && counted(right).is_some(),
        Condition::Not(condition) => watched(condition),
        Condition::All(conditions) | Condition::Any(conditions) => conditions.iter().all(watched),
        Condition::Paid(_)
        | Condition::SpentMana(_)
        | Condition::AbilityNotUsedThisTurn
        | Condition::EchoDue
        | Condition::ItIs(_)
        | Condition::Did
        | Condition::WonFlip
        | Condition::WonClash
        | Condition::Is(..)
        | Condition::EnteredThisTurn(_)
        | Condition::OnBattlefield(_)
        | Condition::Cast(_)
        | Condition::Monstrous(_)
        | Condition::Renowned(_)
        | Condition::Paired(_)
        | Condition::WasControlledBy(..)
        | Condition::HasChosenName(_)
        | Condition::DrewInDrawStep(_)
        | Condition::StartingPlayer(_)
        | Condition::TurnOf(_)
        | Condition::Holds(..)
        | Condition::RingTempted { .. }
        | Condition::CompletedDungeon(_)
        | Condition::CompletedDungeonNamed(..)
        | Condition::AttackedThisTurn(_)
        | Condition::GainedLifeThisTurn(_)
        | Condition::DealtDamageThisTurn(_)
        | Condition::LostLifeThisTurn(_)
        | Condition::CastSpellOfColor(..)
        | Condition::PermanentLeftBattlefield(_)
        | Condition::MeldPair(_)
        | Condition::Token(_) => false,
    }
}

/// Whether `condition` asks a filter predicate of the permanent with the ability or of the
/// permanents it counts.
fn condition_reads_filter(condition: &Condition, mentions: fn(Filter) -> bool) -> bool {
    match condition {
        Condition::Is(_, filter) => mentions(*filter),
        Condition::Compare(..) => compares(
            condition,
            &|n| matches!(n, Counted::Permanents(f) if mentions(*f)),
        ),
        Condition::Not(condition) => condition_reads_filter(condition, mentions),
        Condition::All(conditions) | Condition::Any(conditions) => conditions
            .iter()
            .any(|condition| condition_reads_filter(condition, mentions)),
        Condition::Paid(_)
        | Condition::SpentMana(_)
        | Condition::AbilityNotUsedThisTurn
        | Condition::EchoDue
        | Condition::ItIs(_)
        | Condition::Did
        | Condition::WonFlip
        | Condition::WonClash
        | Condition::EnteredThisTurn(_)
        | Condition::OnBattlefield(_)
        | Condition::Cast(_)
        | Condition::Monstrous(_)
        | Condition::Renowned(_)
        | Condition::Paired(_)
        | Condition::WasControlledBy(..)
        | Condition::HasChosenName(_)
        | Condition::DrewInDrawStep(_)
        | Condition::StartingPlayer(_)
        | Condition::TurnOf(_)
        | Condition::Holds(..)
        | Condition::RingTempted { .. }
        | Condition::CompletedDungeon(_)
        | Condition::CompletedDungeonNamed(..)
        | Condition::AttackedThisTurn(_)
        | Condition::GainedLifeThisTurn(_)
        | Condition::DealtDamageThisTurn(_)
        | Condition::LostLifeThisTurn(_)
        | Condition::CastSpellOfColor(..)
        | Condition::PermanentLeftBattlefield(_)
        | Condition::MeldPair(_)
        | Condition::Token(_) => false,
    }
}

/// Whether `condition` compares an amount, as a static ability's condition reads it
/// ([`counted`]), that `read` accepts.
fn compares(condition: &Condition, read: &dyn Fn(&Counted) -> bool) -> bool {
    let mentions = |amount: &Amount| counted(amount).is_some_and(|n| read(&n));
    match condition {
        Condition::Compare(left, _, right) => mentions(left) || mentions(right),
        Condition::Not(condition) => compares(condition, read),
        Condition::All(conditions) | Condition::Any(conditions) => {
            conditions.iter().any(|condition| compares(condition, read))
        }
        Condition::AbilityNotUsedThisTurn
        | Condition::EchoDue
        | Condition::ItIs(_)
        | Condition::Did
        | Condition::Paid(_)
        | Condition::SpentMana(_)
        | Condition::Is(..)
        | Condition::EnteredThisTurn(_)
        | Condition::OnBattlefield(_)
        | Condition::Cast(_)
        | Condition::Monstrous(_)
        | Condition::Renowned(_)
        | Condition::Paired(_)
        | Condition::WasControlledBy(..)
        | Condition::HasChosenName(_)
        | Condition::MeldPair(_)
        | Condition::Token(_)
        | Condition::WonFlip
        | Condition::WonClash
        | Condition::DrewInDrawStep(_)
        | Condition::StartingPlayer(_)
        | Condition::TurnOf(_)
        | Condition::Holds(..)
        | Condition::RingTempted { .. }
        | Condition::CompletedDungeon(_)
        | Condition::CompletedDungeonNamed(..)
        | Condition::AttackedThisTurn(_)
        | Condition::GainedLifeThisTurn(_)
        | Condition::DealtDamageThisTurn(_)
        | Condition::LostLifeThisTurn(_)
        | Condition::CastSpellOfColor(..)
        | Condition::PermanentLeftBattlefield(_) => false,
    }
}

/// What `condition`, an "as long as" or a state trigger's condition, reads that no layer
/// writes.
pub(super) fn inputs_read(condition: &Condition) -> Inputs {
    let compared = |read: fn(&Counted) -> bool| compares(condition, &read);
    [
        (
            compared(|n| matches!(n, Counted::Counters(_))),
            Inputs::COUNTERS,
        ),
        (compared(|n| matches!(n, Counted::Life(_))), Inputs::LIFE),
        (compared(|n| matches!(n, Counted::Hand)), Inputs::HAND),
        (
            compared(|n| matches!(n, Counted::GraveyardCards(_) | Counted::GraveyardTypes(_))),
            Inputs::GRAVEYARDS,
        ),
        (
            condition_reads_filter(condition, mentions_tapped),
            Inputs::TAPPED,
        ),
        (
            condition_reads_filter(condition, mentions_counter),
            Inputs::ANY_COUNTERS,
        ),
        (asks_turn(condition), Inputs::TURN),
    ]
    .into_iter()
    .filter(|&(reads, _)| reads)
    .fold(Inputs::NONE, |inputs, (_, input)| inputs.union(input))
}

/// Whether every permanent with the same card, ability and controller gets the same answer to
/// this state trigger's `condition`: it is [`watched`] and compares no counters, so it reads
/// only permanents through a filter, a life total or a hand size, all for the controller.
pub fn shared(condition: &Condition) -> bool {
    watched(condition) && !compares(condition, &|n| matches!(n, Counted::Counters(_)))
}

/// Whether a static ability's "as long as" reads the number of `kind` counters on the
/// permanent with the ability, so that a change in it may change whether the ability
/// applies.
pub fn reads_counters(condition: &Condition, kind: CounterKind) -> bool {
    compares(
        condition,
        &|n| matches!(n, Counted::Counters(k) if *k == kind),
    )
}

/// The players of a "during your turn" or "during an opponent's turn" that a static ability's
/// condition can say ([`Condition::TurnOf`]): you, or each opponent, of the permanent's
/// controller. `None` for any other player, which the card table refuses.
const fn turn_of(players: Players) -> Option<Players> {
    match players {
        Players::You | Players::EachOpponent => Some(players),
        Players::EachPlayer
        | Players::Target(_)
        | Players::ControllerOf(_)
        | Players::OwnerOf(_)
        | Players::Enchanted
        | Players::ThatPlayer
        | Players::DefendingPlayer
        | Players::GiftRecipient
        | Players::SubgameNonwinners
        | Players::EachOther(_) => None,
    }
}

/// Whether `condition` asks whose turn it is ([`Condition::TurnOf`]), which only the
/// beginning of a turn changes ([`super::Inputs::TURN`]).
fn asks_turn(condition: &Condition) -> bool {
    condition.any(&|c| matches!(c, Condition::TurnOf(_)))
}

/// Whether [`holds`] reads `condition`.
pub(crate) fn supported(condition: &Condition) -> bool {
    match condition {
        Condition::Paid(_)
        | Condition::OnBattlefield(Objects::This)
        | Condition::Monstrous(Objects::This)
        | Condition::Renowned(Objects::This)
        | Condition::Paired(Objects::This)
        | Condition::Holds(Players::You, vellum_card::PlayerDesignation::CitysBlessing) => true,
        Condition::Compare(left, _, right) => counted(left).is_some() && counted(right).is_some(),
        Condition::Is(Objects::This, filter) => read_by_the_layers(*filter),
        Condition::Not(condition) => supported(condition),
        Condition::All(conditions) | Condition::Any(conditions) => conditions.iter().all(supported),
        Condition::TurnOf(players) => turn_of(*players).is_some(),
        Condition::AbilityNotUsedThisTurn
        | Condition::EchoDue
        | Condition::ItIs(_)
        | Condition::Did
        | Condition::WonFlip
        | Condition::WonClash
        | Condition::Is(..)
        | Condition::EnteredThisTurn(_)
        | Condition::OnBattlefield(_)
        | Condition::Cast(_)
        | Condition::Monstrous(_)
        | Condition::Renowned(_)
        | Condition::Paired(_)
        | Condition::WasControlledBy(..)
        | Condition::SpentMana(_)
        | Condition::HasChosenName(_)
        | Condition::DrewInDrawStep(_)
        | Condition::StartingPlayer(_)
        | Condition::Holds(..)
        | Condition::RingTempted { .. }
        | Condition::CompletedDungeon(_)
        | Condition::CompletedDungeonNamed(..)
        | Condition::AttackedThisTurn(_)
        | Condition::GainedLifeThisTurn(_)
        | Condition::DealtDamageThisTurn(_)
        | Condition::LostLifeThisTurn(_)
        | Condition::CastSpellOfColor(..)
        | Condition::PermanentLeftBattlefield(_)
        | Condition::MeldPair(_)
        | Condition::Token(_) => false,
    }
}

/// Whether `condition` reads the layers' own results: whether the permanent with the ability
/// passes a filter, how many permanents do, what its controller has in hand or in their
/// graveyard, or who its controller is ("during your turn", "your life total"). Such a
/// condition is read as its effect's layer applies, after the preceding layers have settled
/// the characteristics it needs. "You" is the permanent's controller after layer 2
/// applies, so a permanent another player gained control of reads its new controller's
/// turn and life.
pub fn reads_results(condition: &Condition) -> bool {
    match condition {
        // A pair holds while both are creatures one player controls (see CR 702.95e), which
        // layers 2 and 4 settle.
        Condition::Is(..)
        | Condition::TurnOf(_)
        | Condition::Paired(_)
        | Condition::Holds(Players::You, vellum_card::PlayerDesignation::CitysBlessing) => true,
        Condition::Compare(left, _, right) => [left, right].into_iter().any(|amount| {
            matches!(
                amount,
                Amount::Count(_)
                    | Amount::CardTypesAmong(_)
                    | Amount::Life(_)
                    | Amount::Devotion { .. }
            ) && matches!(
                counted(amount),
                Some(
                    Counted::Permanents(_)
                        | Counted::Hand
                        | Counted::GraveyardCards(_)
                        | Counted::GraveyardTypes(_)
                        | Counted::Life(_)
                        | Counted::Devotion(_)
                )
            )
        }),
        Condition::Not(condition) => reads_results(condition),
        Condition::All(conditions) | Condition::Any(conditions) => {
            conditions.iter().any(reads_results)
        }
        Condition::Paid(_)
        | Condition::SpentMana(_)
        | Condition::AbilityNotUsedThisTurn
        | Condition::EchoDue
        | Condition::ItIs(_)
        | Condition::Did
        | Condition::WonFlip
        | Condition::WonClash
        | Condition::EnteredThisTurn(_)
        | Condition::OnBattlefield(_)
        | Condition::Cast(_)
        | Condition::Monstrous(_)
        | Condition::Renowned(_)
        | Condition::WasControlledBy(..)
        | Condition::HasChosenName(_)
        | Condition::DrewInDrawStep(_)
        | Condition::StartingPlayer(_)
        | Condition::Holds(..)
        | Condition::RingTempted { .. }
        | Condition::CompletedDungeon(_)
        | Condition::CompletedDungeonNamed(..)
        | Condition::AttackedThisTurn(_)
        | Condition::GainedLifeThisTurn(_)
        | Condition::DealtDamageThisTurn(_)
        | Condition::LostLifeThisTurn(_)
        | Condition::CastSpellOfColor(..)
        | Condition::PermanentLeftBattlefield(_)
        | Condition::MeldPair(_)
        | Condition::Token(_) => false,
    }
}

/// Whether the only layer result `condition` reads is who controls each permanent: it
/// compares a devotion ([`Amount::Devotion`]) with a number. Devotion counts the mana costs of
/// the permanents a player controls, which copy effects alone change before the layers apply
/// (see CR 700.5a), so of the layers' results it reads only their controllers.
pub fn reads_only_controller(condition: &Condition) -> bool {
    let read = |amount: &Amount| {
        matches!(
            counted(amount),
            Some(Counted::Devotion(_) | Counted::Number(_))
        )
    };
    if let Condition::Compare(left, _, right) = condition {
        read(left) && read(right) && reads_results(condition)
    } else if let Condition::Not(condition) = condition {
        reads_only_controller(condition)
    } else {
        false
    }
}

/// An amount a static ability's condition may compare.
enum Counted {
    /// A number printed on the card.
    Number(u8),
    /// The counters of a kind on the permanent with the ability.
    Counters(CounterKind),
    /// The number of permanents the filter accepts, read for the controller of the
    /// permanent with the ability.
    Permanents(Filter),
    /// The life total of the controller of the permanent with the ability ("you"), or the
    /// total of their opponents' ("each opponent", which in a two-player game is the one
    /// opponent's).
    Life(Players),
    Hand,
    GraveyardCards(Filter),
    GraveyardTypes(GraveyardScope),
    /// The devotion to the colors of the controller of the permanent with the ability
    /// ([`Amount::Devotion`]): the mana symbols of those colors among the mana costs of the
    /// permanents they control.
    Devotion(Colors),
}

/// `amount` as a static ability's condition may compare it, or `None` for any other amount.
fn counted(amount: &Amount) -> Option<Counted> {
    match amount {
        Amount::Fixed(n) => Some(Counted::Number(*n)),
        Amount::Counters(Objects::This, kind) => Some(Counted::Counters(*kind)),
        Amount::Count(Objects::All {
            zone: Zone::Battlefield,
            filter,
        }) if read_by_the_layers(*filter) => Some(Counted::Permanents(*filter)),
        Amount::Count(Objects::InZoneOf {
            zone: Zone::Hand,
            players: Players::You,
            filter: Filter::Any,
        }) => Some(Counted::Hand),
        Amount::Count(Objects::InZoneOf {
            zone: Zone::Graveyard,
            players: Players::You,
            filter: filter @ (Filter::Any | Filter::Types(_)),
        }) => Some(Counted::GraveyardCards(*filter)),
        Amount::Life(players @ (Players::You | Players::EachOpponent)) => {
            Some(Counted::Life(*players))
        }
        Amount::CardTypesAmong(objects) => GraveyardScope::of(objects).map(Counted::GraveyardTypes),
        Amount::Devotion {
            players: Players::You,
            colors,
        } => Some(Counted::Devotion(*colors)),
        Amount::X
        | Amount::ThatMany
        | Amount::Carried
        | Amount::ThoseOf(_)
        | Amount::Count(_)
        | Amount::Times(..)
        | Amount::DividedBy { .. }
        | Amount::Half { .. }
        | Amount::Plus(..)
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
        | Amount::Party(_) => None,
    }
}

/// The filter of "the number of different powers among [permanents]" ([`Amount::DifferentPowers`]),
/// read for the controller of the permanent with the ability, if `amount` is one the layers'
/// results can count. Power is a result of layer 7, so only a condition read after every layer
/// has applied may compare it ([`supported_after_layers`]).
fn different_powers(amount: &Amount) -> Option<Filter> {
    if let Amount::DifferentPowers(Objects::All {
        zone: Zone::Battlefield,
        filter,
    }) = amount
        && read_by_the_layers(*filter)
    {
        Some(*filter)
    } else {
        None
    }
}

/// Whether [`holds`] reads `condition` once every layer has applied, as a static ability's
/// rule change for players is (see [CR 613.11]): "These effects are applied after all other
/// continuous effects have been applied." Besides what [`supported`] accepts, it may compare
/// the number of different powers among permanents, as coven does
/// ([`Amount::DifferentPowers`]).
///
/// [CR 613.11]: https://yawgatog.com/resources/magic-rules/#R61311
pub(crate) fn supported_after_layers(condition: &Condition) -> bool {
    let amount = |amount: &Amount| counted(amount).is_some() || different_powers(amount).is_some();
    if let Condition::Compare(left, _, right) = condition {
        amount(left) && amount(right)
    } else if let Condition::Not(condition) = condition {
        supported_after_layers(condition)
    } else if let Condition::All(conditions) | Condition::Any(conditions) = condition {
        conditions.iter().all(supported_after_layers)
    } else {
        supported(condition)
    }
}

/// Whether a static ability's "as long as" holds for the permanent at battlefield position
/// `at`. The state gives the base values. The layer results so far determine which
/// permanents pass a filter and how many do.
///
/// # Panics
///
/// If the condition needs a permanent and `at` is outside the battlefield list, or if
/// [`applied`](super::applied) refuses the condition.
pub fn holds<L: Layout>(
    s: &State<L>,
    at: usize,
    condition: &Condition,
    results: &impl LayerResults,
) -> bool {
    let amount = |amount: &Amount| match counted(amount) {
        None if let Some(filter) = different_powers(amount) => {
            i64::try_from(results.different_powers(filter)).unwrap_or(i64::MAX)
        }
        Some(Counted::Number(n)) => i64::from(n),
        Some(Counted::Counters(kind)) => {
            use crate::layout::Number as _;
            s.counters_of(s.battlefield()[at], kind).to_i64()
        }
        Some(Counted::Hand) => i64::from(results.own_hand()),
        Some(Counted::GraveyardCards(filter)) => {
            i64::try_from(results.own_graveyard_cards(filter)).unwrap_or(i64::MAX)
        }
        Some(Counted::GraveyardTypes(scope)) => {
            i64::try_from(results.graveyard_types(scope)).expect("card types fit in i64")
        }
        Some(Counted::Permanents(filter)) => {
            i64::try_from(results.count(filter)).unwrap_or(i64::MAX)
        }
        Some(Counted::Life(players)) => life(s, players, results),
        Some(Counted::Devotion(colors)) => i64::from(results.devotion(colors)),
        None => unreachable!("the card table refuses a static ability that compares this"),
    };
    match condition {
        // See CR 702.33d: a permanent remembers each kind of cost its spell paid.
        Condition::Paid(kind) => s.paid(s.battlefield()[at], *kind),
        // See CR 701.37b: a permanent stays monstrous until it leaves the battlefield.
        Condition::Monstrous(Objects::This) => s.is_monstrous(s.battlefield()[at]),
        // See CR 702.112b: "Once a permanent becomes renowned, it stays renowned until it
        // leaves the battlefield."
        Condition::Renowned(Objects::This) => {
            (s.marks(s.battlefield()[at])).contains(crate::memos::ObjectMarks::RENOWNED)
        }
        // See CR 702.95e: paired while both are creatures one player controls, read from the
        // layer results so far, which the layers fill in place.
        Condition::Paired(Objects::This) => s.paired_with(s.battlefield()[at]).is_some(),
        Condition::Compare(
            Amount::Count(Objects::All {
                zone: Zone::Battlefield,
                filter,
            }),
            Comparison::AtLeast,
            Amount::Fixed(1),
        ) => results.any(*filter),
        Condition::Compare(Amount::Counters(Objects::This, kind), cmp, Amount::Fixed(n)) => {
            use crate::layout::Number as _;
            let count = s.counters_of(s.battlefield()[at], *kind).to_i64();
            cmp.holds_wide(count, i64::from(*n))
        }
        Condition::Compare(left, comparison, right) => {
            comparison.holds_wide(amount(left), amount(right))
        }
        Condition::Is(Objects::This, filter) => results.is(*filter),
        Condition::Holds(
            Players::You,
            designation @ vellum_card::PlayerDesignation::CitysBlessing,
        ) => s.holds_designation(results.you(), *designation),
        // The layers ask this only of an object at a battlefield position.
        Condition::OnBattlefield(Objects::This) => true,
        Condition::Not(condition) => !holds(s, at, condition, results),
        Condition::All(conditions) => conditions.iter().all(|c| holds(s, at, c, results)),
        Condition::Any(conditions) => conditions.iter().any(|c| holds(s, at, c, results)),
        // See CR 102.1: "The active player is the player whose turn it is." Read of the
        // controller after layer 2, as a life total is above.
        Condition::TurnOf(players) => {
            let yours = s.turn().active() == results.you();
            yours == matches!(turn_of(*players), Some(Players::You))
        }
        Condition::AbilityNotUsedThisTurn
        | Condition::EchoDue
        | Condition::ItIs(_)
        | Condition::Did
        | Condition::WonFlip
        | Condition::WonClash
        | Condition::Is(..)
        | Condition::EnteredThisTurn(_)
        | Condition::OnBattlefield(_)
        | Condition::Cast(_)
        | Condition::Monstrous(_)
        | Condition::Renowned(_)
        | Condition::Paired(_)
        | Condition::WasControlledBy(..)
        | Condition::SpentMana(_)
        | Condition::HasChosenName(_)
        | Condition::DrewInDrawStep(_)
        | Condition::StartingPlayer(_)
        | Condition::Holds(..)
        | Condition::RingTempted { .. }
        | Condition::CompletedDungeon(_)
        | Condition::CompletedDungeonNamed(..)
        | Condition::AttackedThisTurn(_)
        | Condition::GainedLifeThisTurn(_)
        | Condition::DealtDamageThisTurn(_)
        | Condition::LostLifeThisTurn(_)
        | Condition::CastSpellOfColor(..)
        | Condition::PermanentLeftBattlefield(_)
        | Condition::MeldPair(_)
        | Condition::Token(_) => {
            unreachable!("the card table refuses a static ability with this condition")
        }
    }
}

/// The life total of `players` as a static ability's amount reads it (see CR 119.1: a player's
/// life total), from the state as the layers apply.
fn life<L: Layout>(s: &State<L>, players: Players, results: &impl LayerResults) -> i64 {
    // Read as the layer applies ([`reads_results`]), so this is the controller after
    // layer 2: a permanent another player gained control of reads that player's life.
    let controller = results.you();
    let who = match players {
        Players::You => PlayerSet::only(controller),
        Players::EachOpponent
        | Players::EachPlayer
        | Players::Target(_)
        | Players::ControllerOf(_)
        | Players::OwnerOf(_)
        | Players::Enchanted
        | Players::ThatPlayer
        | Players::DefendingPlayer
        | Players::GiftRecipient
        | Players::SubgameNonwinners
        | Players::EachOther(_) => s.opponents_of(controller),
    };
    who.in_seat_order()
        .map(|p| {
            use crate::layout::Number as _;
            s.player(p).life().to_i64()
        })
        .fold(0i64, i64::saturating_add)
}
