//! Attack and block requirements and restrictions ([CR 508.1c], [CR 508.1d], [CR 509.1b],
//! [CR 509.1c], [CR 702.111b]): finds the most requirements any legal completion of the current
//! partial declaration can obey, and filters offered picks to those that can still reach it.
//!
//! Every function here is out of line (`#[cold]` / `#[inline(never)]`) and called only when
//! [`Capability::CombatRequirements`] is set, so games without combat requirements or menace
//! pay one capability test.
//!
//! [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
//! [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
//! [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
//! [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
//! [CR 702.111b]: https://yawgatog.com/resources/magic-rules/#R702111b
//!
//! Implements: CR 702.111b

use super::attack_cost::{self, AttackCosts, AttackSource};
use super::attacks_player;
use super::{banding, can_block, eligible_attackers, eligible_blockers_with};
use crate::actions::goad;
use crate::bitboard::Bitboard;
use crate::continuous::combat_rules::{combat_rules_for, combat_rules_on};
use crate::decision::{Candidates, OPTIONS, Opt};
use crate::engine::{collapse, interchangeable};
use crate::fixed::Full;
use crate::ids::{Seat, SlotId};
use crate::layout::{Layout, Queue};
use crate::state::{AttackTarget, RuleKind, State};
use crate::table::{Capability, GameTable};
use vellum_card::Governed;
use vellum_kernel::stacks::TokenMultiplicity as _;

mod blocks;
use blocks::BlockBoard;

/// Populates the legal attacker picks (including `Opt::Done` and banding options) when
/// [`Capability::CombatRequirements`] is set ([CR 508.1c], [CR 508.1d]).
///
/// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
/// [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
#[cold]
#[inline(never)]
#[allow(
    clippy::too_many_lines,
    reason = "The fast path, requirements search and banding picks share the declaration inputs."
)]
pub(super) fn attack_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    list: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let attackers = collapse(s, eligible_attackers::<L, false>(s, t).collect());
    let limit = attack_limit(s, t, s.turn().active());
    let declared = attack_cost::attacking(s);
    let has_alone = !t.rules_of(RuleKind::Alone).is_empty();
    let count = usize::try_from(s.count_objects(declared)).unwrap_or(usize::MAX);
    // With no room for another attacker, the requirements already obeyed are maximal.
    if !has_alone && (count >= limit || attackers.is_empty()) {
        if count <= limit {
            list.push(Opt::Done)?;
        }
        return Ok(());
    }
    let costs = AttackCosts::of(s, t)?;
    let costs = costs.as_ref();
    let has_requirement = !(t.rules_of(RuleKind::MustAttack))
        .union(t.rules_of(RuleKind::Goaded))
        .is_empty()
        && !costs.is_some_and(AttackCosts::waives);

    // With neither an individual requirement nor a restriction on attacking alone,
    // only the player limit and the cost to attack can rule out a pick.
    let (done, kept) = if !has_alone && !has_requirement {
        let mut kept = Bitboard::EMPTY;
        if count < limit {
            match costs {
                None => kept = attackers,
                Some(costs) => {
                    let paying = attack_cost::attacking_the_player(s, declared)
                        + u64::from(costs.new_attackers_pay());
                    for &slot in s
                        .battlefield()
                        .iter()
                        .filter(|&&slot| attackers.contains(slot))
                    {
                        let mut with_pick = declared;
                        if !L::Multiplicity::SUPPORTED || s.multiplicity(slot) == 1 {
                            with_pick.insert(slot);
                        }
                        if costs.pays(s, t, paying, with_pick)? {
                            kept.insert(slot);
                        }
                    }
                }
            }
        }
        (count <= limit, kept)
    } else {
        let rules = |slot| -> Result<AttackPick<L::Slot>, Full> {
            let required = if has_requirement {
                must_attack_count(s, t, slot)?
            } else {
                0
            };
            let alone = has_alone && cant_attack_alone(s, t, slot);
            Ok(AttackPick {
                slot,
                required,
                alone,
            })
        };
        let mut chosen = Chosen::default();
        for &slot in s
            .battlefield()
            .iter()
            .filter(|&&slot| declared.contains(slot))
        {
            let pick = rules(slot)?;
            chosen = chosen.with(pick.required, pick.alone);
        }
        let board = AttackBoard {
            declared,
            chosen,
            limit,
            paying: costs.map_or(0, |_| attack_cost::attacking_the_player(s, declared)),
            eligible: eligible_attackers::<L, false>(s, t)
                .map(rules)
                .collect::<Result<_, _>>()?,
        };
        let goal = board.best(s, t, None, costs)?.unwrap_or(0);
        let done = chosen.count <= limit
            && !(chosen.count == 1 && chosen.sole_alone)
            && chosen.obeyed >= u16::from(goal);
        let mut kept = Bitboard::EMPTY;
        for &pick in &board.eligible {
            if attackers.contains(pick.slot)
                && board
                    .best(s, t, Some(pick), costs)?
                    .is_some_and(|n| n >= goal)
            {
                kept.insert(pick.slot);
            }
        }
        (done, kept)
    };
    if done {
        list.push(Opt::Done)?;
    }
    Candidates::<L>::extend_options(list, kept, |out, slot| {
        out.push(Opt::attack(slot))?;
        if L::Multiplicity::SUPPORTED && !has_alone && !has_requirement {
            let mult = s.multiplicity(slot);
            if mult > 1
                && count.saturating_add(usize::try_from(mult).unwrap_or(usize::MAX)) <= limit
            {
                let payable = match costs {
                    None => true,
                    Some(costs) => {
                        let extra = if costs.new_attackers_pay() { mult } else { 0 };
                        let paying =
                            attack_cost::attacking_the_player(s, declared).saturating_add(extra);
                        let mut with_all = declared;
                        with_all.insert(slot);
                        costs.pays(s, t, paying, with_all)?
                    }
                };
                if payable {
                    out.push(Opt::AttackAll(slot))?;
                }
            }
        }
        Ok(())
    })?;
    if t.can(Capability::Banding) {
        banding::append_attack_options(s, t, kept, list, |slot, first| {
            let Some(costs) = costs.filter(|costs| !costs.new_attackers_pay()) else {
                return Ok(true);
            };
            // Joining a band fixes the creature's target (see CR 702.22d: "All creatures in
            // an attacking band must attack the same player, planeswalker, or battle."),
            // skipping the target decision that checks the cost of attacking the player.
            if !matches!(
                s.object(first).attack_target(),
                Some(AttackTarget::Player(_))
            ) {
                return Ok(true);
            }
            let mut attackers = declared;
            attackers.insert(slot);
            costs.pays(
                s,
                t,
                attack_cost::attacking_the_player(s, declared) + 1,
                attackers,
            )
        })?;
    }
    Ok(())
}

/// Populates the legal blocker picks (`Opt::Done` and `Opt::Block`) when
/// [`Capability::CombatRequirements`] is set ([CR 509.1b], [CR 509.1c]).
///
/// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
/// [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
#[cold]
#[inline(never)]
pub(super) fn block_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    list: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let board = BlockBoard::of(s, t, player);
    let able = collapse(s, blockers_against(s, t, player, board.attackers).collect());
    let (done, kept) = board.options(s, t, able);
    if done {
        list.push(Opt::Done)?;
    }
    Candidates::<L>::extend_options(list, kept, |out, slot| out.push(Opt::Block(slot)))
}

/// Filters the attackers `blocker` can block to those that lead to a legal completion obeying
/// the most requirements ([CR 509.1b], [CR 509.1c]).
///
/// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
/// [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
#[cold]
#[inline(never)]
pub(super) fn block_targets<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    blocker: L::Slot,
) -> Bitboard<L::Slot> {
    let board = BlockBoard::of(s, t, s.controller(blocker));
    let attackers = collapse(s, board.legal_targets(s, t, blocker));
    board.targets(s, t, blocker, attackers)
}

/// Checks whether to open `player`'s block declaration using the same ordinary eligibility
/// check as the declaration without walking the whole battlefield for each defender.
#[cold]
pub(super) fn can_declare_blockers<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> bool {
    let attackers = s
        .battlefield()
        .iter()
        .copied()
        .filter(|&slot| is_blockable(s.object(slot).attack_target()))
        .collect();
    blockers_against(s, t, player, attackers).next().is_some()
}

fn is_blockable<L: Layout>(target: Option<AttackTarget<L>>) -> bool {
    matches!(
        target,
        Some(AttackTarget::Player(_) | AttackTarget::Planeswalker(_) | AttackTarget::Battle(_))
    )
}

fn blockers_against<'a, L: Layout>(
    s: &'a State<L>,
    t: &'a GameTable,
    player: Seat,
    attackers: Bitboard<L::Slot>,
) -> impl Iterator<Item = L::Slot> + 'a {
    eligible_blockers_with(s, t, player, move |blocker, already_blocking| {
        attackers.any(|attacker| {
            (!already_blocking || !s.object(blocker).blocks(attacker))
                && can_block(s, t, blocker, attacker)
        })
    })
}

/// The maximum number of attackers `player` may declare this combat ([CR 508.1c]).
///
/// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
#[cold]
#[inline(never)]
fn attack_limit<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> usize {
    let rules = combat_rules_for(s, t, player).common(t.rules_of(RuleKind::CombatLimit));
    rules
        .iter()
        .filter_map(|id| {
            if let Governed::CombatLimit { attackers, .. } = t.rule(id).what {
                attackers.map(usize::from)
            } else {
                None
            }
        })
        .min()
        .unwrap_or(usize::MAX)
}

/// The maximum number of blockers `player` may declare this combat ([CR 509.1b]).
///
/// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
#[cold]
#[inline(never)]
fn block_limit<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> u8 {
    let rules = combat_rules_for(s, t, player).common(t.rules_of(RuleKind::CombatLimit));
    rules
        .iter()
        .filter_map(|id| {
            if let Governed::CombatLimit { blockers, .. } = t.rule(id).what {
                blockers
            } else {
                None
            }
        })
        .min()
        .unwrap_or(u8::MAX)
}

/// Number of requirements `slot` can obey by attacking: its `MustAttack` requirements, if it
/// is goaded those of each player who goaded it, and of its requirements to attack some players
/// this turn those that attacking the best of the defending players obeys
/// ([`goad::obeyed_by_attacking`]).
#[cold]
#[inline(never)]
fn must_attack_count<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> Result<u8, Full> {
    let on = combat_rules_on(s, t, slot);
    let mut count = u32::try_from(on.common(t.rules_of(RuleKind::MustAttack)).iter().count())
        .expect("fewer rule changes than fit in u32");
    let goaded = !on.common(t.rules_of(RuleKind::Goaded)).is_empty();
    let toward_players = attacks_player::count(t, on);
    if goaded || toward_players > 0 {
        count -= toward_players;
        let goaders = if goaded {
            goad::goaders_of(s, t, slot)
        } else {
            crate::PlayerSet::default()
        };
        let toward = |player| attacks_player::obeyed_by(s, t, slot, on, player);
        count += goad::obeyed_by_attacking(s, t, goaders, toward)?;
    }
    Ok(u8::try_from(count).unwrap_or(u8::MAX))
}

/// Whether `slot` cannot attack alone ([CR 508.1c]).
///
/// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
#[cold]
#[inline(never)]
fn cant_attack_alone<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    let rules = combat_rules_on(s, t, slot).common(t.rules_of(RuleKind::Alone));
    rules
        .iter()
        .any(|id| matches!(t.rule(id).what, Governed::Alone { attack: true, .. }))
}

/// Whether `slot` cannot block alone ([CR 509.1b]).
///
/// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
#[cold]
#[inline(never)]
fn cant_block_alone<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    let rules = combat_rules_on(s, t, slot).common(t.rules_of(RuleKind::Alone));
    rules
        .iter()
        .any(|id| matches!(t.rule(id).what, Governed::Alone { block: true, .. }))
}

/// The creatures a declaration of attackers already has, as the requirements solver counts
/// them: how many, whether the first can't attack alone, and how many requirements they obey.
#[derive(Clone, Copy, Default)]
struct Chosen {
    count: usize,
    sole_alone: bool,
    obeyed: u16,
}

impl Chosen {
    /// The same with one more creature, which obeys `required` requirements by attacking.
    fn with(self, required: u8, alone: bool) -> Chosen {
        Chosen {
            count: self.count + 1,
            sole_alone: if self.count == 0 {
                alone
            } else {
                self.sole_alone
            },
            obeyed: self.obeyed + u16::from(required),
        }
    }
}

/// An eligible attacker and the rules that apply if it is selected.
#[derive(Clone, Copy)]
struct AttackPick<S> {
    slot: S,
    required: u8,
    alone: bool,
}

/// The parts of an attack declaration shared by every proposed pick of the same decision.
struct AttackBoard<S: SlotId> {
    declared: Bitboard<S>,
    chosen: Chosen,
    limit: usize,
    paying: u64,
    eligible: Vec<AttackPick<S>>,
}

impl<S: SlotId> AttackBoard<S> {
    /// Maximum requirements a legal completion with the optional extra attacker can obey.
    #[cold]
    #[inline(never)]
    fn best<L: Layout<Slot = S>>(
        &self,
        s: &State<L>,
        t: &GameTable,
        extra: Option<AttackPick<S>>,
        costs: Option<&AttackCosts<L>>,
    ) -> Result<Option<u8>, Full> {
        let mut chosen = self.chosen;
        let mut attackers = self.declared;
        if let Some(pick) = extra {
            chosen = chosen.with(pick.required, pick.alone);
            attackers.insert(pick.slot);
        }
        let remaining = self
            .eligible
            .iter()
            .copied()
            .filter(|pick| extra.is_none_or(|extra| pick.slot != extra.slot));
        let best = match costs {
            None => best_of(
                self.limit,
                chosen,
                remaining.map(|pick| (pick.required, pick.alone)).collect(),
            ),
            Some(costs) => {
                let paying = self.paying + u64::from(extra.is_some() && costs.new_attackers_pay());
                best_paid_attack(
                    s, t, costs, self.limit, chosen, attackers, paying, remaining,
                )?
            }
        };
        Ok(best.map(|v| u8::try_from(v).unwrap_or(u8::MAX)))
    }
}

/// [`AttackBoard::best`] with a cost to attack in force: `chosen` and `attackers` are the creatures
/// declared with the candidate, of which `paying` attack the defending player and so pay.
///
/// With no planeswalker to attack instead, every requirement is waived, so the question is
/// only whether a legal completion can be paid for. Adding an attacker never makes one cheaper,
/// so the declaration itself is the completion to test, or with one more attacker if its one
/// creature can't attack alone.
///
/// With a planeswalker, creatures declared from now on attack it for free, but those that
/// will tap take their mana from what pays for the creatures already attacking the player.
/// The search counts such creatures by the mana they would take away. The rest are added
/// as freely as with no cost.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn best_paid_attack<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    costs: &AttackCosts<L>,
    limit: usize,
    chosen: Chosen,
    attackers: Bitboard<L::Slot>,
    paying: u64,
    eligible: impl Iterator<Item = AttackPick<L::Slot>>,
) -> Result<Option<u16>, Full> {
    if chosen.count > limit {
        return Ok(None);
    }
    if costs.new_attackers_pay() {
        if chosen.count == 0 {
            return Ok(Some(0));
        }
        if !costs.pays(s, t, paying, attackers)? {
            return Ok(None);
        }
        if chosen.count == 1 && chosen.sole_alone {
            if limit < 2 {
                return Ok(None);
            }
            for other in eligible {
                let mut with_other = attackers;
                with_other.insert(other.slot);
                if costs.pays(s, t, paying + 1, with_other)? {
                    return Ok(Some(0));
                }
            }
            return Ok(None);
        }
        return Ok(Some(0));
    }
    if paying == 0 {
        let optional = eligible.map(|pick| (pick.required, pick.alone)).collect();
        return Ok(best_of(limit, chosen, optional));
    }
    if !costs.pays(s, t, paying, attackers)? {
        return Ok(None);
    }

    let mut classes: Vec<SourceClass<L::Slot>> = Vec::new();
    let mut free = Vec::new();
    for AttackPick { slot, required, .. } in eligible {
        let Some(source) = costs.tapped_source(s, t, slot) else {
            free.push((required, false));
            continue;
        };
        if let Some(class) = classes.iter_mut().find(|class| {
            class.source == source
                && (source != AttackSource::Rich || interchangeable(s, class.members[0].0, slot))
        }) {
            class.members.push((slot, required));
        } else {
            classes.push(SourceClass {
                source,
                members: vec![(slot, required)],
            });
        }
    }
    for class in &mut classes {
        // Given a count to exclude from the funds, take the attackers that obey the most
        // requirements. At least one attacker already attacks the player, so none of these
        // creatures would attack alone.
        class
            .members
            .sort_unstable_by_key(|&(_, required)| std::cmp::Reverse(required));
    }
    classes.sort_unstable_by_key(|class| std::cmp::Reverse(class.members[0].1));
    let search = PaidAttackSearch {
        limit,
        free: &free,
        pays: |attackers| costs.pays(s, t, paying, attackers),
    };
    let mut best = None;
    search.visit(&classes, chosen, attackers, &mut best)?;
    Ok(best)
}

struct SourceClass<S> {
    source: AttackSource,
    members: Vec<(S, u8)>,
}

struct PaidAttackSearch<'a, P> {
    limit: usize,
    free: &'a [(u8, bool)],
    pays: P,
}

impl<P> PaidAttackSearch<'_, P> {
    /// The declared attack is payable on entry. Stop a branch if its best completion with
    /// unlimited mana cannot improve the result. Stop taking members of a class when adding
    /// the next member makes payment impossible.
    fn visit<S: SlotId>(
        &self,
        classes: &[SourceClass<S>],
        chosen: Chosen,
        attackers: Bitboard<S>,
        best: &mut Option<u16>,
    ) -> Result<(), Full>
    where
        P: Fn(Bitboard<S>) -> Result<bool, Full>,
    {
        *best = (*best).max(best_of(self.limit, chosen, self.free.to_vec()));
        if classes.is_empty() || chosen.count == self.limit {
            return Ok(());
        }
        let mut all = self.free.to_vec();
        all.extend(
            classes
                .iter()
                .flat_map(|class| class.members.iter().map(|&(_, req)| (req, false))),
        );
        let upper = best_of(self.limit, chosen, all);
        for (i, class) in classes.iter().enumerate() {
            let mut chosen = chosen;
            let mut attackers = attackers;
            for &(slot, required) in class.members.iter().take(self.limit - chosen.count) {
                // An optional attacker can only help if the first attacker needs company.
                if required == 0
                    && (chosen.count > 1 || !chosen.sole_alone || !self.free.is_empty())
                {
                    break;
                }
                if *best >= upper {
                    return Ok(());
                }
                attackers.insert(slot);
                if !(self.pays)(attackers)? {
                    break;
                }
                chosen = chosen.with(required, false);
                self.visit(&classes[i + 1..], chosen, attackers, best)?;
            }
        }
        Ok(())
    }
}

/// The most requirements a legal declaration of `chosen` and some of `optional`, each with the
/// requirements it would obey and whether it can't attack alone, obeys, no more than `limit`
/// attacking: `None` if there is none.
fn best_of(limit: usize, chosen: Chosen, mut optional: Vec<(u8, bool)>) -> Option<u16> {
    if chosen.count > limit {
        return None;
    }
    let mut best: Option<u16> = None;
    let mut consider = |val: u16| {
        best = Some(best.map_or(val, |cur| cur.max(val)));
    };
    // k = 0 attackers.
    if chosen.count == 0 {
        consider(0);
    }
    // k = 1 attacker.
    if limit >= 1 {
        if chosen.count == 1 {
            if !chosen.sole_alone {
                consider(chosen.obeyed);
            }
        } else if chosen.count == 0
            && let Some(max_single) = optional
                .iter()
                .filter(|&&(_, alone)| !alone)
                .map(|&(req, _)| u16::from(req))
                .max()
        {
            consider(max_single);
        }
    }
    // k >= 2 attackers: no creature attacks alone, so any subset up to `limit` is legal.
    if limit >= 2 && chosen.count + optional.len() >= 2 {
        let take = (limit - chosen.count).min(optional.len());
        optional.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
        let added: u16 = optional.iter().take(take).map(|&(r, _)| u16::from(r)).sum();
        consider(chosen.obeyed + added);
    }
    best
}
