//! Costs to attack (see [CR 508.1d], see [CR 508.1h], see [CR 508.1i], see [CR 508.1j]), as
//! "Creatures can't attack you unless their controller pays {2} for each creature they control
//! that's attacking you." makes one: which picks of the attack declaration can still be paid
//! for, and the payment once the attackers are chosen and tapped.
//!
//! The total is fixed once the attackers are chosen and is paid after they tap, so a chosen
//! attacker without vigilance can't tap for mana to pay it. An attacker is offered only while
//! the total for it and those already chosen can be paid without the chosen attackers that
//! will tap. Attacking a planeswalker costs nothing, so while the defending player controls
//! one the test is made of attacking the player instead.
//!
//! With more than one defending player, each player's cost applies only to the creatures
//! attacking that player (see CR 802.3a). The total paid and the players offered to each
//! attacker are exact. The test of which creatures may attack at all uses the dearest
//! player's cost for every creature attacking a player, and counts a player whose attack
//! costs nothing as a free target as it does a planeswalker: it may refuse an attack whose
//! costs differ by player, but never offers one that can't be paid.
//!
//! Every function here is reached only in a game with [`Capability::CombatRequirements`] and
//! is out of line.
//!
//! [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
//! [CR 508.1h]: https://yawgatog.com/resources/magic-rules/#R5081h
//! [CR 508.1i]: https://yawgatog.com/resources/magic-rules/#R5081i
//! [CR 508.1j]: https://yawgatog.com/resources/magic-rules/#R5081j
//!
//! Implements: none. The combat module declares the rules of declaring attackers.

use vellum_card::{Hybrid, ManaCost};
use vellum_kernel::Number as _;
use vellum_kernel::stacks::TokenMultiplicity as _;

use crate::bitboard::Bitboard;
use crate::card::{AbilityKind, Keywords, Types};
use crate::continuous::combat_rules::{attack_cost, times};
use crate::decision::{Decision, OPTIONS, Opt};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::mana::{self, Funds};
use crate::objects::face_down;
use crate::profile::Payment;
use crate::replacement::event::Sink;
use crate::state::{AttackTarget, Pending, RuleKind, State};
use crate::table::{Capability, GameTable};

/// The cost to attack in force this declaration, with what the active player could pay it
/// with, found once for the many tests of one decision.
#[derive(Clone, Copy, Debug)]
pub(super) struct AttackCosts<L: Layout> {
    /// What one creature attacking the defending player costs: never zero. With several
    /// defending players, the dearest of their costs by mana value.
    per: ManaCost,
    /// Whether the defending player controls a planeswalker, which can be attacked for free,
    /// or, with several defending players, whether some target costs nothing to attack.
    walker: bool,
    /// The active player's pool and untapped sources.
    funds: Funds<L>,
}

/// The contribution to the attack payment a creature loses by tapping to attack.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AttackSource {
    Plain {
        kinds: u8,
        amount: u8,
    },
    /// Payability can depend on more than the amount and kinds of mana this source makes.
    Rich,
}

impl<L: Layout> AttackCosts<L> {
    /// The cost in force, or `None` if attacking costs nothing.
    #[cold]
    #[inline(never)]
    pub(super) fn of(s: &State<L>, t: &GameTable) -> Result<Option<AttackCosts<L>>, Full> {
        if t.rules_of(RuleKind::AttackCost).is_empty() {
            return Ok(None);
        }
        if s.defending_players().count() > 1 {
            return Self::of_several(s, t);
        }
        let Some(defending) = defending(s) else {
            return Ok(None);
        };
        let per = attack_cost(s, t, defending)?;
        if per.is_zero() {
            return Ok(None);
        }
        Ok(Some(AttackCosts {
            per,
            walker: controls_planeswalker(s, defending),
            funds: Funds::of(s, t, s.turn().active())?,
        }))
    }

    /// [`AttackCosts::of`] with more than one defending player.
    fn of_several(s: &State<L>, t: &GameTable) -> Result<Option<AttackCosts<L>>, Full> {
        let mut per = ManaCost::NONE;
        let mut walker = false;
        for player in s.defending_players().in_seat_order() {
            let cost = attack_cost(s, t, player)?;
            walker |= cost.is_zero() || controls_planeswalker(s, player);
            if cost.mana_value() > per.mana_value() {
                per = cost;
            }
        }
        if per.is_zero() {
            return Ok(None);
        }
        Ok(Some(AttackCosts {
            per,
            walker,
            funds: Funds::of(s, t, s.turn().active())?,
        }))
    }

    /// Whether a requirement to attack is waived for every creature (see [CR 508.1d]): "If a
    /// creature can't attack unless a player pays a cost, that player is not required to pay
    /// that cost, even if attacking with that creature would increase the number of
    /// requirements being obeyed." While the defending player controls a planeswalker, each
    /// creature can attack it without paying, so the requirements stand.
    ///
    /// [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
    pub(super) fn waives(&self) -> bool {
        !self.walker
    }

    /// Whether each creature declared from now on would attack the defending player, so pay
    /// the cost: there is no planeswalker to attack instead.
    pub(super) fn new_attackers_pay(&self) -> bool {
        !self.walker
    }

    /// Whether the active player can pay for `n` creatures attacking the defending player when
    /// `attackers` are the creatures attacking: those of them without vigilance will be tapped
    /// before the cost is paid (see [CR 508.1f]): "The active player taps the chosen creatures."
    ///
    /// [CR 508.1f]: https://yawgatog.com/resources/magic-rules/#R5081f
    pub(super) fn pays(
        &self,
        s: &State<L>,
        t: &GameTable,
        n: u64,
        attackers: Bitboard<L::Slot>,
    ) -> Result<bool, Full> {
        if n == 0 {
            return Ok(true);
        }
        let total = match times::<L::Mana>(self.per, n) {
            Ok(total) => total,
            Err(_) if L::Multiplicity::SUPPORTED => return Ok(false),
            Err(full) => return Err(full),
        };
        Ok(self.funds.pays_without_outlets(
            s,
            t,
            total,
            tapping(s, attackers),
            mana::Paying::NOTHING,
        ))
    }

    /// Groups creatures that will tap as they attack by their contribution to payment. A
    /// generic cost only cares how much mana they make. With priced or changed sources, the
    /// caller groups only interchangeable permanents.
    pub(super) fn tapped_source(
        &self,
        s: &State<L>,
        t: &GameTable,
        slot: L::Slot,
    ) -> Option<AttackSource> {
        if s.derived(slot).keywords.contains(Keywords::VIGILANCE) {
            return None;
        }
        if t.can_either(Capability::PricedMana, Capability::ManaChanges) {
            return (s.intrinsic_mana(t, slot) != 0
                || s.abilities(t, slot)
                    .any(|(_, ability)| ability.kind() == AbilityKind::Mana))
            .then_some(AttackSource::Rich);
        }
        let (kinds, amount) = self.funds.plain_source_capacity(s, t, slot)?;
        Some(AttackSource::Plain {
            kinds: if self.per.symbol_count() == 0 {
                0
            } else {
                kinds
            },
            amount,
        })
    }
}

/// The defending player: in a two-player game, the one player who isn't active.
fn defending<L: Layout>(s: &State<L>) -> Option<Seat> {
    s.players_in_turn_order(s.defending_players()).next()
}

/// Whether `player` controls a planeswalker or protects a battle, which creatures may attack
/// instead of them ([`super::attack_targets`]).
fn controls_planeswalker<L: Layout>(s: &State<L>, player: Seat) -> bool {
    s.permanents_with_derived().any(|(slot, d)| {
        (d.controller == player && d.types.contains(Types::PLANESWALKER))
            || (d.types.contains(Types::BATTLE) && s.protector(slot) == Some(player))
    })
}

/// Of `attackers`, those that will be tapped as they attack: the ones without vigilance
/// (see [CR 702.20b]): "Attacking doesn't cause creatures with vigilance to tap."
///
/// [CR 702.20b]: https://yawgatog.com/resources/magic-rules/#R70220b
pub(super) fn tapping<L: Layout>(s: &State<L>, attackers: Bitboard<L::Slot>) -> Bitboard<L::Slot> {
    attackers.filter(|slot| !s.derived(slot).keywords.contains(Keywords::VIGILANCE))
}

/// The creatures attacking the defending player itself, which pay the cost, rather than a
/// planeswalker, counting stacked tokens by their multiplicity.
pub(super) fn attacking_the_player<L: Layout>(s: &State<L>, attackers: Bitboard<L::Slot>) -> u64 {
    let facing_player = attackers.filter(|slot| {
        matches!(
            s.object(slot).attack_target(),
            Some(AttackTarget::Player(_))
        )
    });
    s.count_objects(facing_player)
}

/// The creatures attacking.
#[inline]
pub(super) fn attacking<L: Layout>(s: &State<L>) -> Bitboard<L::Slot> {
    (s.battlefield().iter())
        .copied()
        .filter(|&slot| s.object(slot).is_attacking())
        .collect()
}

/// Removes attacking the defending player from `targets`, what the creature just chosen may
/// attack, when the cost for it and the others attacking that player can't be paid. It is
/// offered only while the defending player controls a planeswalker: the creature was offered
/// because it could attack that for free.
#[cold]
#[inline(never)]
pub(super) fn keep_payable_targets<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    targets: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    if s.defending_players().count() > 1 {
        return keep_payable_players(s, t, targets);
    }
    let Some(costs) = AttackCosts::of(s, t)? else {
        return Ok(());
    };
    // The creature just chosen attacks the player until another target is chosen for it.
    let attackers = attacking(s);
    if costs.pays(s, t, attacking_the_player(s, attackers), attackers)? {
        return Ok(());
    }
    let mut kept: L::Queue<Opt<L>, OPTIONS> = Default::default();
    for &opt in targets.as_slice() {
        if opt != Opt::Defender(None) {
            kept.push(opt)?;
        }
    }
    *targets = kept;
    Ok(())
}

/// Of the players offered to the creature just chosen, keeps those the active player can pay
/// to attack, with the other attackers attacking what they attack now, in a game with more
/// than one defending player. Each player's cost counts only the creatures attacking that
/// player (see CR 802.3a). The creature just chosen attacks the first defending player in turn
/// order until its target is chosen.
#[cold]
#[inline(never)]
fn keep_payable_players<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    targets: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    if t.rules_of(RuleKind::AttackCost).is_empty() {
        return Ok(());
    }
    let Pending::DeclareAttackers {
        attacker: Some(chosen),
    } = *s.pending()
    else {
        return Ok(());
    };
    let attackers = attacking(s);
    let funds = Funds::<L>::of(s, t, s.turn().active())?;
    let mut kept: L::Queue<Opt<L>, OPTIONS> = Default::default();
    for &opt in targets.as_slice() {
        let keep = if let Opt::AttackPlayer(player) = opt {
            let owed = total_with(s, t, attackers, Some((chosen, player)))?;
            owed.is_zero()
                || funds.pays_without_outlets(
                    s,
                    t,
                    owed,
                    tapping(s, attackers),
                    mana::Paying::NOTHING,
                )
        } else {
            true
        };
        if keep {
            kept.push(opt)?;
        }
    }
    *targets = kept;
    Ok(())
}

/// The total cost to attack for the creatures declared, all now chosen (see [CR 508.1h]): what
/// one creature attacking each defending player costs, once for each creature attacking that
/// player (see CR 802.3a).
///
/// [CR 508.1h]: https://yawgatog.com/resources/magic-rules/#R5081h
#[cold]
#[inline(never)]
fn total<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    attackers: Bitboard<L::Slot>,
) -> Result<ManaCost<L::Mana>, Full> {
    total_with(s, t, attackers, None)
}

/// [`total`] with `moved`, a creature of `attackers` and a defending player, counted as
/// attacking that player whatever it attacks now.
fn total_with<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    attackers: Bitboard<L::Slot>,
    moved: Option<(L::Slot, Seat)>,
) -> Result<ManaCost<L::Mana>, Full> {
    let mut sum = ManaCost {
        generic: L::Mana::ZERO,
        symbols: [0; 6],
        x: 0,
        hybrid: Hybrid::NONE,
    };
    let several = s.defending_players().count() > 1;
    for player in s.players_in_turn_order(s.defending_players()) {
        let facing = attackers.filter(|slot| match moved {
            Some((chosen, to)) if chosen == slot => to == player,
            _ => {
                matches!(s.object(slot).attack_target(), Some(AttackTarget::Player(p)) if !several || p == player)
            }
        });
        let n = s.count_objects(facing);
        if n == 0 {
            continue;
        }
        sum = plus(sum, times(attack_cost(s, t, player)?, n)?)?;
    }
    Ok(sum)
}

/// Two totals of costs to attack together. [`Full`] if a fixed layout can't count the sum.
fn plus<N: vellum_kernel::UnsignedNumber>(
    a: ManaCost<N>,
    b: ManaCost<N>,
) -> Result<ManaCost<N>, Full> {
    let generic = a
        .generic
        .to_u64()
        .checked_add(b.generic.to_u64())
        .and_then(N::try_from_u64)
        .ok_or(Full::here())?;
    let mut symbols = a.symbols;
    for (sum, &more) in symbols.iter_mut().zip(b.symbols.iter()) {
        *sum = sum.checked_add(more).ok_or(Full::here())?;
    }
    Ok(ManaCost {
        generic,
        symbols,
        x: 0,
        hybrid: a.hybrid.plus(b.hybrid),
    })
}

/// Pays the total cost to attack, once the attackers have tapped, then announces the attack;
/// or asks how to pay it, and announces the attack once it is paid ([`pay`]).
#[cold]
#[inline(never)]
pub(super) fn pay_then_announce<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    let attackers = attacking(s);
    let owed = total(s, t, attackers)?;
    if owed.is_zero() {
        return super::finish::announce_attack(s, t, sink, attackers);
    }
    if !begin_payment(s, t, sink, owed)? {
        return Ok(());
    }
    super::finish::announce_attack(s, t, sink, attacking(s))
}

/// Begins paying the total cost to attack, `owed`, after the attackers have tapped
/// (see [CR 508.1i]): "If any of the costs require mana, the active player then has a chance
/// to activate mana abilities", and (see [CR 508.1j]) "Once the player has enough mana in their
/// mana pool, they pay all costs in any order." One plan is paid without asking; several, or
/// paying by hand, are asked one answer at a time. Returns whether all of it is paid.
#[cold]
#[inline(never)]
fn begin_payment<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    owed: ManaCost<L::Mana>,
) -> Result<bool, Full> {
    let player = s.turn().active();
    if s.profile().payment != Payment::Manual {
        let greedy = s.profile().payment == Payment::Greedy;
        let plans = face_down::plans(s, t, sink, player, owed, greedy)?;
        debug_assert!(!plans.is_empty(), "an attack offered is paid for");
        if let Some(plan) = plans.only()
            && !crate::turn::stops::asks_payment(s, player)
        {
            face_down::pay_plan(s, t, sink, player, owed, plan)?;
            return Ok(true);
        }
    }
    s.ask(Pending::PayingToAttack { remaining: owed });
    Ok(false)
}

/// The question of paying what is left of the cost to attack, `remaining`: a plan, or under
/// manual payment the next source (§10).
#[cold]
#[inline(never)]
pub(crate) fn decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    remaining: ManaCost<L::Mana>,
) -> Result<Decision<L>, Full> {
    face_down::special_action_payment(s, t, sink, s.turn().active(), remaining)
}

/// Applies an answer to the question of paying the cost to attack, then finishes the
/// declaration once all of it is paid.
#[cold]
#[inline(never)]
pub(crate) fn pay<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    remaining: ManaCost<L::Mana>,
    option: Opt<L>,
) -> Result<(), Full> {
    let player = s.turn().active();
    let remaining = face_down::pay_mana(s, t, sink, player, remaining, option)?;
    if remaining.is_zero() {
        s.settle_question();
        sink.together();
        let declared = super::finish::announce_attack(s, t, sink, attacking(s));
        sink.apart();
        declared
    } else {
        s.ask(Pending::PayingToAttack { remaining });
        Ok(())
    }
}

/// Whether some card of the game may make attacking cost something: one test of the
/// capability every combat rule sets, so a game with none asks nothing more. The cost itself
/// is found out of line ([`AttackCosts::of`], [`total`]).
#[inline]
pub(super) fn possible(t: &GameTable) -> bool {
    t.can(Capability::CombatRequirements)
}
