//! Damage proposed before it is dealt, and the replacement and prevention effects that
//! modify it ([CR 616.1]): protection, prevention shields from the Effects store, the
//! prevention effect of shield counters ([CR 122.1c]), static abilities that prevent all
//! damage to players, and static abilities that multiply damage.
//!
//! Implements: CR 122.1c, CR 615.6, CR 615.9, CR 615.12, CR 702.16e, CR 702.16j
//!
//! [CR 616.1]: https://yawgatog.com/resources/magic-rules/#R6161
//! [CR 122.1c]: https://yawgatog.com/resources/magic-rules/#R1221c

use crate::card::{Ability, AbilityKind, Effect, ObjectAbility, Replaced, Replacement, Rewrite};
use crate::continuous::rule_change;
use crate::decision::{Decision, DecisionKind, OPTIONS, Opt};
use crate::filter::Evaluate;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::replacement::event::{Recipient, ReplacementKind};
use crate::replacement::protection;
use crate::state::{
    ChosenSource, CounterKind, ObjectRef, RuleKind, ShieldAt, ShieldLimit, State, Subject, Zone,
    ZoneKey,
};
use crate::table::{Capability, GameTable};

use vellum_card::prompt::Purpose;
use vellum_card::{Filter, Prompt, Words};

/// Damage proposed before it is dealt: the proposal that prevention and replacement effects
/// of damage rewrite ([`damage`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Damage<L: Layout> {
    pub source: ObjectRef<L>,
    pub to: Recipient<L>,
    pub amount: L::Count,
    /// It is combat damage (see [CR 510.2]).
    ///
    /// [CR 510.2]: https://yawgatog.com/resources/magic-rules/#R5102
    pub combat: bool,
    /// It can be prevented: no effect says it can't ([CR 615.12]), "Some effects state that
    /// damage “can’t be prevented.” If unpreventable damage would be dealt, any applicable
    /// prevention effects are still applied to it. Those effects won’t prevent any damage,
    /// but any additional effects they have will take place. Existing damage prevention
    /// shields won’t be reduced by damage that can’t be prevented." The one prevention effect
    /// here with an additional effect is a shield counter's, which removes a shield counter
    /// even from a permanent dealt damage that can't be prevented ([`Change::ShieldCounter`]).
    ///
    /// [CR 615.12]: https://yawgatog.com/resources/magic-rules/#R61512
    pub preventable: bool,
    /// The recipient is a permanent whose shield counters' prevention effect has already
    /// removed a counter for damage dealt at the same time, so it prevents this damage
    /// without removing another ([CR 122.1c]): shield counters create "a single prevention
    /// effect", and combat damage from several sources is dealt simultaneously (see CR 510.2).
    /// [`damage`] returns it set when a shield counter applied to this damage, so the combat
    /// damage step sets it for the recipient's later damage of the step. Damage that is not
    /// dealt at the same time as other damage to the same recipient starts with it unset.
    ///
    /// [CR 122.1c]: https://yawgatog.com/resources/magic-rules/#R1221c
    pub shielded: bool,
}

/// Applies the replacement and prevention effects of damage to `proposal`: protection
/// ([CR 702.16e]), "Any damage that would be dealt by sources that have the stated quality to
/// a permanent or player with protection is prevented"; shields matching the recipient or
/// source; and static abilities that multiply damage. Prevented damage is never dealt
/// ([CR 615.6]): "If damage that would be dealt is prevented, it never happens."
///
/// Gated on the kind: while no effect gives protection, no permanent replaces damage, no
/// shield is on anything and no card in the game uses shield counters, the proposal is
/// returned as built after three ANDs.
///
/// [`Full`] if the layout's scratch lists fill or a choice of order stops the run
/// ([`super::answer`]).
///
/// [CR 702.16e]: https://yawgatog.com/resources/magic-rules/#R70216e
/// [CR 615.6]: https://yawgatog.com/resources/magic-rules/#R6156
#[inline]
pub(crate) fn damage<L: Layout>(
    game: &mut Game<'_, L>,
    proposal: Damage<L>,
) -> Result<Damage<L>, Full> {
    if game.table().can(Capability::Morph) && proposal.amount > L::Count::default() {
        turn_up_before_damage(game, &proposal)?;
    }
    let s = game.state();
    let live = s
        .replacing()
        .is_some_and(|r| r.protects() || r.replaces(ReplacementKind::Damage));
    let counters =
        game.table().can(Capability::CounterReplacements) && shield_counters(s, &proposal);
    if !live
        && !counters
        && !s.has_prevention_shields()
        && !player_protected(s, game.table(), &proposal)
    {
        return Ok(proposal);
    }
    replaced(game, proposal)
}

/// Whether the shield counters' prevention effect applies to `p` ([CR 122.1c]): its recipient
/// is a permanent with a shield counter on it, or one whose last counter that effect removed
/// for damage dealt at the same time ([`Damage::shielded`]), which it still prevents. Read
/// only in a game with a card that can put one on a permanent.
///
/// [CR 122.1c]: https://yawgatog.com/resources/magic-rules/#R1221c
#[cold]
#[inline(never)]
fn shield_counters<L: Layout>(s: &State<L>, p: &Damage<L>) -> bool {
    match p.to {
        Recipient::Permanent(r) => {
            s.is_current(r)
                && (p.shielded || s.counters_of(r.slot, CounterKind::Shield) > L::Count::default())
        }
        Recipient::Player(_) => false,
    }
}

/// Turns face up a face-down source or recipient of the damage that is turned face up as it
/// would deal or be dealt damage ([`crate::objects::face_down::before_use`]). Out of line: only
/// a game with face-down permanents comes here.
#[cold]
#[inline(never)]
fn turn_up_before_damage<L: Layout>(game: &mut Game<'_, L>, p: &Damage<L>) -> Result<(), Full> {
    let (s, t, sink) = (&mut *game.state, game.table, &mut *game.sink);
    if s.is_current(p.source) {
        crate::objects::face_down::before_use(s, t, sink, p.source.slot)?;
    }
    if let Recipient::Permanent(to) = p.to
        && s.is_current(to)
    {
        crate::objects::face_down::before_use(s, t, sink, to.slot)?;
    }
    Ok(())
}

/// Whether the damage would be dealt to a player with protection from everything, which
/// prevents it ([CR 702.16j]): "All damage that would be dealt to such a permanent or player is
/// prevented." One AND while no card in the game gives a player protection.
///
/// [CR 702.16j]: https://yawgatog.com/resources/magic-rules/#R70216j
#[inline]
fn player_protected<L: Layout>(s: &State<L>, t: &GameTable, p: &Damage<L>) -> bool {
    matches!(p.to, Recipient::Player(player) if rule_change::protected_from_everything(s, t, player))
}

/// A replacement or prevention effect of damage, by where it comes from: what [CR 614.5]
/// counts as having applied. "A replacement effect doesn't invoke itself repeatedly; it gets
/// only one opportunity to affect an event or any modified events that may replace that
/// event."
///
/// [CR 614.5]: https://yawgatog.com/resources/magic-rules/#R6145
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key<S> {
    /// The recipient's protection.
    Protection,
    /// The single prevention effect of the recipient's shield counters (CR 122.1c).
    ShieldCounter,
    /// A shield of the Effects store, by its timestamp.
    Shield(u16),
    /// A static ability of a permanent, which may be one of a card under it.
    Ability(S, ObjectAbility),
}

/// What an effect that applies does to the damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Change {
    /// Prevents all of it without using up a shield.
    PreventAll,
    /// Uses up a shield that prevents the next instance of damage (see [CR 615.8]),
    /// "regardless of how much damage that is."
    ///
    /// [CR 615.8]: https://yawgatog.com/resources/magic-rules/#R6158
    PreventNextTime,
    /// Prevents up to what is left of a shield of an amount (see [CR 615.7]).
    ///
    /// [CR 615.7]: https://yawgatog.com/resources/magic-rules/#R6157
    PreventSome,
    /// Multiplies it by N.
    Multiply(u8),
    /// The prevention effect of shield counters ([CR 122.1c]): "If damage would be dealt to
    /// this permanent, prevent that damage and remove a shield counter from it." It removes
    /// one counter however many the permanent has, unless [`Damage::shielded`] says one was
    /// already removed for damage dealt at the same time. With `prevents` unset the damage
    /// can't be prevented, and only the counter is removed ([CR 615.12]): "any additional
    /// effects they have will take place."
    ///
    /// [CR 122.1c]: https://yawgatog.com/resources/magic-rules/#R1221c
    /// [CR 615.12]: https://yawgatog.com/resources/magic-rules/#R61512
    ShieldCounter { prevents: bool },
}

/// An effect that applies to the damage now: where it comes from, what it does, the shield's
/// place in the store for a shield, and the object a player choosing an order is shown for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Candidate<S> {
    key: Key<S>,
    change: Change,
    at: usize,
    shown: Option<S>,
}

/// The scratch lists in [`replaced`] hold this many effects in `Small` and grow in `Large`.
const MOST: usize = 16;

type Candidates<L> = <L as Layout>::Queue<Option<Candidate<<L as Layout>::Slot>>, MOST>;

/// [`damage`] once some effect may apply: the loop of [CR 616.1]: "If two or more replacement
/// and/or prevention effects are attempting to modify the way an event affects an object or
/// player, the affected object's controller (or its owner if it has no controller) or the
/// affected player chooses one to apply". The effects that apply and have not applied are
/// collected, one is applied, and they are collected again ([CR 616.1f]): "Once the chosen
/// effect has been applied, this process is repeated (taking into account only replacement or
/// prevention effects that would now be applicable) until there are no more left to apply."
/// Once no damage is left, nothing is left to modify. None of these is a self-replacement
/// effect or changes control, copies or turns a face (CR 616.1a to 616.1d), so any may be
/// chosen ([CR 616.1e]): "Any of the applicable replacement and/or prevention effects may be
/// chosen."
///
/// [CR 616.1]: https://yawgatog.com/resources/magic-rules/#R6161
/// [CR 616.1f]: https://yawgatog.com/resources/magic-rules/#R6161f
/// [CR 616.1e]: https://yawgatog.com/resources/magic-rules/#R6161e
#[cold]
#[inline(never)]
fn replaced<L: Layout>(game: &mut Game<'_, L>, mut p: Damage<L>) -> Result<Damage<L>, Full> {
    let mut applied = L::Queue::<Option<Key<L::Slot>>, MOST>::default();
    while p.amount > L::Count::default() {
        let found = candidates(game.state(), game.table(), &p, applied.as_slice())?;
        let Some(c) = choose(game, &p, found.as_slice())? else {
            break;
        };
        applied.push(Some(c.key))?;
        p.amount = match c.change {
            Change::PreventAll => L::Count::default(),
            Change::PreventNextTime | Change::PreventSome => {
                p.amount - game.state.prevent_with(c.at, p.amount)
            }
            Change::Multiply(n) => {
                vellum_kernel::Number::checked_mul(p.amount, n.into()).ok_or(Full::here())?
            }
            Change::ShieldCounter { prevents } => {
                if !p.shielded
                    && let Recipient::Permanent(r) = p.to
                {
                    let one = <L::Count as vellum_kernel::Number>::ONE;
                    crate::zones::counters::remove_from_object(game, r, CounterKind::Shield, one)?;
                    p.shielded = true;
                }
                if prevents {
                    L::Count::default()
                } else {
                    p.amount
                }
            }
        };
    }
    Ok(p)
}

/// The effects that apply to `p` now and are not among `applied`, protection first, then the
/// shields in the order they began, then the static abilities in the order of the
/// battlefield.
fn candidates<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    p: &Damage<L>,
    applied: &[Option<Key<L::Slot>>],
) -> Result<Candidates<L>, Full> {
    let mut found = Candidates::<L>::default();
    let mut add = |c: Candidate<L::Slot>| {
        if applied.contains(&Some(c.key)) {
            Ok(())
        } else {
            found.push(Some(c))
        }
    };
    // CR 615.12: "Existing damage prevention shields won’t be reduced by damage that
    // can’t be prevented." Protection and shields here have no additional effects, and a
    // shield counter's prevention effect is still applied for its additional effect.
    // Damage replacements that aren't prevention still apply.
    let preventable = p.preventable && !unpreventable(s, t);
    if t.can(Capability::CounterReplacements) && shield_counters(s, p) {
        add(Candidate {
            key: Key::ShieldCounter,
            change: Change::ShieldCounter {
                prevents: preventable,
            },
            at: 0,
            shown: None,
        })?;
    }
    if preventable {
        let protected = match p.to {
            Recipient::Permanent(r) => protection::protected(s, t, r.slot, p.source.slot),
            Recipient::Player(_) => player_protected(s, t, p),
        };
        if protected {
            add(Candidate {
                key: Key::Protection,
                change: Change::PreventAll,
                at: 0,
                shown: None,
            })?;
        }
        if let Recipient::Player(player) = p.to
            && s.replacing()
                .is_some_and(|r| r.replaces(ReplacementKind::Damage))
        {
            prevented_to_player(s, t, player, &mut add)?;
        }
        if s.has_prevention_shields() {
            for shield in s.shields_for(subject(p.to), p.source, p.combat) {
                if applies(s, t, p, shield) {
                    let change = match shield.shield.limit {
                        ShieldLimit::All => Change::PreventAll,
                        ShieldLimit::NextTime => Change::PreventNextTime,
                        ShieldLimit::Next(_) => Change::PreventSome,
                    };
                    add(Candidate {
                        key: Key::Shield(shield.timestamp),
                        change,
                        at: shield.at,
                        shown: if change == Change::PreventSome {
                            shown(s, t, shield)?
                        } else {
                            None
                        },
                    })?;
                }
            }
        }
    }
    if s.replacing()
        .is_some_and(|r| r.replaces(ReplacementKind::Damage))
    {
        let multiplies = |_, a: &Ability, r: &Replacement| match *r {
            Replacement {
                replaces: Replaced::Damage,
                rewrite: Rewrite::Multiply(n),
            } if a.kind() == AbilityKind::Replacement => Some(n),
            _ => None,
        };
        for (slot, ability, a, n) in super::replacements(s, t, ReplacementKind::Damage, multiplies)
        {
            crate::coverage::hit(a);
            add(Candidate {
                key: Key::Ability(slot, ability),
                change: Change::Multiply(n),
                at: 0,
                shown: Some(slot),
            })?;
        }
    }
    Ok(found)
}

/// Adds the static abilities that prevent all damage that would be dealt to `player`
/// ([`Replaced::DamageTo`]): "Prevent all damage that would be dealt to you." Its players are
/// read for the controller of the permanent with the ability. Out of line: only a game with
/// such a card or a damage multiplier comes here.
#[cold]
#[inline(never)]
fn prevented_to_player<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    add: &mut impl FnMut(Candidate<L::Slot>) -> Result<(), Full>,
) -> Result<(), Full> {
    let prevents = |_, a: &Ability, r: &Replacement| match *r {
        Replacement {
            replaces: Replaced::DamageTo(players),
            rewrite: Rewrite::PreventAll,
        } if a.kind() == AbilityKind::Replacement => Some(players),
        _ => None,
    };
    for (slot, ability, a, players) in super::replacements(s, t, ReplacementKind::Damage, prevents)
    {
        if crate::filter::is_for(&players, player, s.controller(slot)) {
            crate::coverage::hit(a);
            add(Candidate {
                key: Key::Ability(slot, ability),
                change: Change::PreventAll,
                at: 0,
                shown: Some(slot),
            })?;
        }
    }
    Ok(())
}

/// Whether a rule change makes damage unpreventable for everyone. It is in force for the
/// active player whenever it is in force for any player.
fn unpreventable<L: Layout>(s: &State<L>, t: &GameTable) -> bool {
    let of_kind = t.rules_of(RuleKind::CantPreventDamage);
    !of_kind.is_empty() && !s.rules_for(s.turn().active()).common(of_kind).is_empty()
}

/// The effect of `found` to apply next, or none when none applies.
///
/// One that prevents all the damage is applied first, favoring effects that persist,
/// without asking: every order then ends with no damage dealt, and this one uses up the fewest
/// shields, which is what the affected player would choose. A shield counter that prevents
/// damage counts as using nothing up once it has removed a counter for damage dealt at the
/// same time, and otherwise comes after a shield that prevents the next damage, which ends
/// with the turn while the counter stays. Shields of an amount are applied
/// in the order they began, and multipliers in the order found, which give the same damage in
/// any order. The one choice that changes how much damage is dealt is a multiplier against a
/// shield of an amount (Furnace of Rath's ruling: "That player can either (a) prevent 4
/// damage first and then let Furnace of Rath double the remaining 1 damage, taking 2 damage,
/// or (b) double the damage to 10 and then prevent 4 damage, taking 6 damage."): the affected
/// player is asked which applies first, the shield first by default. A shield whose card is
/// in no public zone cannot be shown, and is applied first without asking.
fn choose<L: Layout>(
    game: &mut Game<'_, L>,
    p: &Damage<L>,
    found: &[Option<Candidate<L::Slot>>],
) -> Result<Option<Candidate<L::Slot>>, Full> {
    let found = || found.iter().flatten().copied();
    let counter = Change::ShieldCounter { prevents: true };
    if let Some(all) = found()
        .find(|c| c.change == Change::PreventAll || (c.change == counter && p.shielded))
        .or_else(|| found().find(|c| c.change == Change::PreventNextTime))
        .or_else(|| found().find(|c| c.change == counter))
    {
        return Ok(Some(all));
    }
    let shield = found().find(|c| c.change == Change::PreventSome);
    let multiplier = found().find(|c| matches!(c.change, Change::Multiply(_)));
    let (Some(shield), Some(multiplier)) = (shield, multiplier) else {
        return Ok(found().next());
    };
    let (Some(shown), Some(permanent)) = (shield.shown, multiplier.shown) else {
        return Ok(Some(shield));
    };
    let mut options = <L::Queue<Opt<L>, OPTIONS>>::default();
    options.push_bounded(Opt::Object(shown));
    options.push_bounded(Opt::Object(permanent));
    let d = Decision::options(
        affected(game.state(), p.to),
        DecisionKind::ChooseObject,
        options,
        Prompt::new(Purpose::Replace),
    );
    let c = super::answer(game.state, game.sink, &d)?;
    Ok(Some(match d.candidates.option(c) {
        Some(Opt::Object(slot)) if slot == permanent => multiplier,
        _ => shield,
    }))
}

/// Whether `shield` applies to `p`: a shield against any source does, and one for a chosen
/// source does to damage from that object while it still passes the filter it was chosen
/// with ([CR 615.9]): "When the source would deal damage, the shield rechecks the source's
/// properties. If the properties no longer match, the damage isn't prevented or replaced and
/// the shield isn't used up." The filter is read for the affected player.
///
/// [CR 615.9]: https://yawgatog.com/resources/magic-rules/#R6159
fn applies<L: Layout>(s: &State<L>, t: &GameTable, p: &Damage<L>, shield: ShieldAt<L>) -> bool {
    let Some(chosen) = shield.shield.from else {
        return true;
    };
    // A shield outlives the object that made it, so its filter is read through the color
    // words it kept.
    let words = Words::of_color_changes(chosen.colors);
    chosen.object == p.source
        && s.is_current(p.source)
        && chosen_with(t, shield.source, chosen)
            .is_none_or(|filter| filter.matches(s, t, p.source.slot, affected(s, p.to), &words))
}

/// The filter a source was chosen with for a shield of the card `card`: the `from` of the
/// prevention instruction in the ability that made it.
#[allow(
    clippy::disallowed_methods,
    reason = "reads an ability by the face and place a chosen source recorded"
)]
fn chosen_with<L: Layout>(
    t: &GameTable,
    card: L::Card,
    chosen: ChosenSource<L>,
) -> Option<&'static Filter> {
    let face = t.def(card).face(chosen.face);
    let ability = match chosen.ability {
        Some(ability) => face.ability(ability),
        None => face
            .abilities
            .iter()
            .find(|a| a.kind() == AbilityKind::Spell)?,
    };
    let crate::card::Behavior::Data(effect) = ability.body() else {
        return None;
    };
    prevention_filter(effect)
}

/// The filter of the first prevention instruction in `effect` that names one.
#[expect(
    clippy::too_many_lines,
    reason = "the exhaustive match classifies each effect instruction"
)]
fn prevention_filter(effect: &'static Effect) -> Option<&'static Filter> {
    match *effect {
        Effect::PreventDamage {
            from: Some(filter), ..
        } => Some(filter),
        Effect::Sequence(effects) => effects.iter().find_map(prevention_filter),
        Effect::RollDie(vellum_card::Roll { results, .. }) => results
            .iter()
            .flat_map(|row| row.effect)
            .find_map(prevention_filter),
        Effect::If {
            then, otherwise, ..
        } => prevention_filter(then).or_else(|| otherwise.and_then(prevention_filter)),
        Effect::May { effect, .. }
        | Effect::Unless { effect, .. }
        | Effect::ForEachPlayer { effect, .. }
        | Effect::ForEachObject { effect, .. } => prevention_filter(effect),
        Effect::Repeat { body, stop, .. } => {
            prevention_filter(body).or_else(|| stop.action().and_then(prevention_filter))
        }
        Effect::Choose { .. }
        | Effect::ChooseCards { .. }
        | Effect::KeepByTypeSacrificeRest { .. }
        | Effect::SacrificeChosen { .. }
        | Effect::ChooseAtRandom(_)
        | Effect::LookAt { .. }
        | Effect::ChooseValue { .. }
        | Effect::Counter(_)
        | Effect::CounterInto { .. }
        | Effect::CopySpell { .. }
        | Effect::Destroy { .. }
        | Effect::Regenerate(_)
        | Effect::Tap(_)
        | Effect::Untap(_)
        | Effect::SkipNextUntap(_)
        | Effect::Unattach(_)
        | Effect::PhaseOut(_)
        | Effect::Goad(_)
        | Effect::SetPrepared { .. }
        | Effect::Exile(_)
        | Effect::ExileUntilThisLeaves(_)
        | Effect::ExileLinked(_)
        | Effect::Sacrifice(_)
        | Effect::ReturnToHand(_)
        | Effect::PutIntoGraveyard(_)
        | Effect::ReturnToBattlefield(_)
        | Effect::PutOntoBattlefield(_)
        | Effect::ReturnTransformed { .. }
        | Effect::Transform(_)
        | Effect::Meld(_)
        | Effect::Flip(_)
        | Effect::Reveal(_)
        | Effect::PutIntoLibrary { .. }
        | Effect::PutBack { .. }
        | Effect::PutAnyOnBottom { .. }
        | Effect::Shuffle { .. }
        | Effect::ChangeSpeed { .. }
        | Effect::ShuffleInto { .. }
        | Effect::Dig { .. }
        | Effect::ExileUntil { .. }
        | Effect::RevealUntil { .. }
        | Effect::Fateseal { .. }
        | Effect::Wish { .. }
        | Effect::Search { .. }
        | Effect::SearchZones { .. }
        | Effect::Draw { .. }
        | Effect::Discard { .. }
        | Effect::DiscardCards(_)
        | Effect::DiscardUpTo { .. }
        | Effect::DiscardAtRandom { .. }
        | Effect::Mill { .. }
        | Effect::Scry { .. }
        | Effect::Surveil { .. }
        | Effect::Explore(_)
        | Effect::Keyword(_)
        | Effect::ManifestDread(_)
        | Effect::Manifest(_)
        | Effect::Amass { .. }
        | Effect::Subgame
        | Effect::FlipCoin(_)
        | Effect::DealDamage { .. }
        | Effect::PreventDamage { .. }
        | Effect::GainLife { .. }
        | Effect::LoseLife { .. }
        | Effect::CreateTokens { .. }
        | Effect::CreateTappedTokens { .. }
        | Effect::CreateSizedTokens(_)
        | Effect::CreateAttackingTokens { .. }
        | Effect::CreateCopies { .. }
        | Effect::BecomeCopy { .. }
        | Effect::Mutate(_)
        | Effect::AddCounters { .. }
        | Effect::Earthbend { .. }
        | Effect::AddPlayerCounters { .. }
        | Effect::MayPayCounters { .. }
        | Effect::MayPayAnyCounters { .. }
        | Effect::MayPay { .. }
        | Effect::RemoveCounters { .. }
        | Effect::RemoveAllCounters(_)
        | Effect::DoubleCounters { .. }
        | Effect::Monstrosity(_)
        | Effect::Adapt(_)
        | Effect::MarkAbilityUsed
        | Effect::ItBecomes(_)
        | Effect::Proliferate
        | Effect::AddMana { .. }
        | Effect::AddManaOfKind { .. }
        | Effect::AddManaInAnyCombination { .. }
        | Effect::AddManaOfOneColor { .. }
        | Effect::AddProduct { .. }
        | Effect::Modify { .. }
        | Effect::ChangeText { .. }
        | Effect::ExchangeControl(..)
        | Effect::Fight(..)
        | Effect::Attach { .. }
        | Effect::ChangeRule { .. }
        | Effect::ChangeMana { .. }
        | Effect::GainFlashback(_)
        | Effect::PermitCast { .. }
        | Effect::MayCast { .. }
        | Effect::UntapUpTo { .. }
        | Effect::Delay { .. }
        | Effect::GrantTrigger { .. }
        | Effect::Reflexive { .. }
        | Effect::GetEmblem { .. }
        | Effect::WinGame(_)
        | Effect::TakeDesignation { .. }
        | Effect::VentureIntoUndercity { .. }
        | Effect::Venture { .. }
        | Effect::RingTempts(_)
        | Effect::LoseGame(_)
        | Effect::ControlPlayer(_)
        | Effect::RestartGame { .. }
        | Effect::CumulativeUpkeep
        | Effect::OnStack(_)
        | Effect::EndTurn
        | Effect::AdditionalStep(_)
        | Effect::AdditionalPhases { .. }
        | Effect::ExtraTurn(..) => None,
    }
}

/// The object a player choosing an order is shown for a shield: its card, while that card is
/// in a public zone.
fn shown<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    shield: ShieldAt<L>,
) -> Result<Option<L::Slot>, Full> {
    let mut public = s.zone(ZoneKey::Stack);
    for player in s.players().in_seat_order() {
        for zone in [Zone::Battlefield, Zone::Graveyard, Zone::Exile] {
            public |= s.zone(ZoneKey::Of(player, zone));
        }
    }
    let copies = public.filter(|slot| s.card_behind(slot) == Some(shield.source));
    Ok(s.in_game_order(t, copies)?.as_slice().first().copied())
}

/// What a shield on the recipient is on.
fn subject<L: Layout>(to: Recipient<L>) -> Subject<L> {
    match to {
        Recipient::Player(player) => Subject::Player(player),
        Recipient::Permanent(r) => Subject::Object(r),
    }
}

/// The player who chooses the order of the effects on damage to `to` (CR 616.1): the player
/// dealt it, or the controller of the permanent dealt it.
fn affected<L: Layout>(s: &State<L>, to: Recipient<L>) -> Seat {
    match to {
        Recipient::Player(player) => player,
        Recipient::Permanent(r) => s.controller(r.slot),
    }
}
