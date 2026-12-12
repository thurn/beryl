//! Combat damage ([CR 510]): which creatures assign it in a step, how attackers and blockers
//! divide it, and dealing it.
//!
//! [CR 510]: https://yawgatog.com/resources/magic-rules/#R510
//!
//! Implements: CR 510, CR 702.2c, CR 702.4, CR 702.19b, CR 702.19d

use super::{banding, damage, stacks};
use super::{blockers_of, has, in_combat_now};
use vellum_kernel::stacks::TokenMultiplicity as _;
use vellum_kernel::{Number as _, UnsignedNumber as _};

use crate::bitboard::Bitboard;
use crate::card::{Keywords, Prompt, Purpose};
use crate::continuous::rule_change;
use crate::decision::{Candidates, Choice, Decision, DecisionKind, OPTIONS, Opt};
use crate::engine::collapse;
use crate::fixed::Full;
use crate::game::Game;
use crate::game::life;
use crate::ids::Seat;
use crate::layout::{Layout, PerPlayer, Queue, Small, Table};
use crate::replacement::event::{EventKind, Listens, Recipient, Sink};
use crate::stack::trigger::damage::{CombatTotals, add_combat_dealt, match_combat_dealt};
use crate::state::{
    AttackTarget, BATTLEFIELD, CombatRole, LethalAssignment, ObjectRef, Pending, State, TurnStep,
};
use crate::table::{Capability, GameTable};

mod batch;
mod exact_damage;
mod life_lost;

pub(crate) use exact_damage::decision as exact_decision;

const STRIKES_FIRST: Keywords = Keywords::FIRST_STRIKE.union(Keywords::DOUBLE_STRIKE);

/// Whether combat starts with a first-strike damage step ([CR 510.4]): "If at least one
/// attacking or blocking creature has first strike ... or double strike ... as the combat
/// damage step begins, the only creatures that assign combat damage in that step are those
/// with first strike or double strike."
///
/// [CR 510.4]: https://yawgatog.com/resources/magic-rules/#R5104
pub fn first_strike_step<L: Layout>(s: &State<L>) -> bool {
    s.battlefield()
        .iter()
        .any(|&slot| in_combat_now(s, slot) && s.derived(slot).keywords.intersects(STRIKES_FIRST))
}

/// Whether a creature in combat assigns damage now. In the second step, [CR 510.4] names
/// "the remaining attackers and blockers that had neither first strike nor double strike as
/// the first combat damage step began, as well as the remaining attackers and blockers that
/// currently have double strike."
///
/// [CR 702.4c] says "Removing double strike from a creature during the first combat damage step
/// will stop it from assigning combat damage in the second combat damage step."
/// [CR 702.4d] says "Giving double strike to a creature with first strike after it has already
/// dealt combat damage in the first combat damage step will allow the creature to assign
/// combat damage in the second combat damage step."
///
/// [CR 510.4]: https://yawgatog.com/resources/magic-rules/#R5104
/// [CR 702.4c]: https://yawgatog.com/resources/magic-rules/#R7024c
/// [CR 702.4d]: https://yawgatog.com/resources/magic-rules/#R7024d
pub(super) fn assigns_now<L: Layout>(s: &State<L>, slot: L::Slot) -> bool {
    if !in_combat_now(s, slot) {
        return false;
    }
    if s.turn().step() == TurnStep::FirstStrikeDamage {
        s.derived(slot).keywords.intersects(STRIKES_FIRST)
    } else {
        !s.object(slot).struck_first() || has(s, slot, Keywords::DOUBLE_STRIKE)
    }
}

/// The combat damage a creature assigns ([CR 510.1a]): "Each attacking creature and each blocking
/// creature assigns combat damage equal to its power. Creatures that would assign 0 or less damage
/// this way don't assign combat damage at all."
///
/// [CR 510.1a]: https://yawgatog.com/resources/magic-rules/#R5101a
pub(super) fn power<L: Layout>(s: &State<L>, slot: L::Slot) -> L::Count {
    L::Count::try_from_i64(s.derived(slot).power.to_i64().max(0))
        .expect("positive power fits the layout's count")
}

/// The damage that would be lethal to a creature: its toughness less the damage already marked on
/// it (see [CR 120.6]): "If the total damage marked on a creature is greater than or equal to its
/// toughness, that creature has been dealt lethal damage". At least 1.
///
/// Under [CR 702.2c], "Any nonzero amount of combat damage assigned to a creature by a source with
/// deathtouch is considered to be lethal damage for the purposes of determining if excess damage
/// is being dealt."
///
/// [CR 120.6]: https://yawgatog.com/resources/magic-rules/#R1206
/// [CR 702.2c]: https://yawgatog.com/resources/magic-rules/#R7022c
fn lethal_damage<L: Layout>(s: &State<L>, slot: L::Slot, deathtouch: bool) -> L::Count {
    let per_token = if deathtouch {
        1_u64
    } else {
        let left = s.derived(slot).toughness.to_i64() - s.object(slot).damage().to_i64();
        u64::try_from(left.max(1)).expect("at least 1")
    };
    stacks::lethal_damage_scaled(s, slot, per_token)
}

/// What an attacker attacks, as a recipient of its damage: nothing once a planeswalker or
/// battle it attacked has left the battlefield (CR 510.1b), nor once a player it attacked has left the
/// game (see [CR 800.4e]): "If combat damage would be assigned to a player who has left the
/// game, that damage isn't assigned."
///
/// [CR 800.4e]: https://yawgatog.com/resources/magic-rules/#R8004e
pub(super) fn attacked<L: Layout>(s: &State<L>, target: AttackTarget<L>) -> Option<Recipient<L>> {
    match target {
        AttackTarget::Player(player) if s.has_departures() && !s.players().contains(player) => None,
        AttackTarget::Player(player) => Some(Recipient::Player(player)),
        AttackTarget::Planeswalker(walker) | AttackTarget::Battle(walker) => {
            Some(Recipient::Permanent(s.object_ref(walker)))
        }
        AttackTarget::Removed => None,
    }
}

/// The player who divides an attacker's or blocker's combat damage.
///
/// Under [CR 510.1c], a blocked creature "assigns its combat damage to those creatures divided as
/// its controller chooses among them." Under [CR 510.1d], a creature blocking multiple attackers
/// "assigns its combat damage divided as its controller chooses among them."
///
/// [CR 510.1c]: https://yawgatog.com/resources/magic-rules/#R5101c
/// [CR 510.1d]: https://yawgatog.com/resources/magic-rules/#R5101d
pub fn assigner<L: Layout>(s: &State<L>, t: &GameTable, creature: L::Slot) -> Seat {
    if t.can(Capability::Banding)
        && let Some(player) = banding::assigner(s, t, creature)
    {
        return player;
    }
    s.controller(creature)
}

/// The next attacker whose damage needs dividing. A lone blocker takes all the damage or,
/// against trample, enough to leave the most damage for the attacked player.
fn next_attacker<L: Layout>(s: &State<L>, done: Bitboard<L::Slot>) -> Option<L::Slot> {
    s.battlefield().iter().copied().find(|&slot| {
        s.object(slot).is_blocked()
            && !done.contains(slot)
            && assigns_now(s, slot)
            && !power(s, slot).is_zero()
            && blockers_of(s, slot).count() > 1
    })
}

/// As [CR 510.1] directs, "First, the active player announces how each attacking creature assigns its
/// combat damage, then the defending player announces how each blocking creature assigns its
/// combat damage." Only games that allow multiple blocks look for blockers that must divide.
///
/// [CR 510.1]: https://yawgatog.com/resources/magic-rules/#R5101
fn next_division<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    done: Bitboard<L::Slot>,
) -> Option<L::Slot> {
    let attacker = next_attacker(s, done);
    if attacker.is_some() || !rule_change::multiple_blocks_possible(t) {
        attacker
    } else {
        next_blocker(s, done)
    }
}

#[cold]
#[inline(never)]
fn next_blocker<L: Layout>(s: &State<L>, done: Bitboard<L::Slot>) -> Option<L::Slot> {
    s.battlefield().iter().copied().find(|&slot| {
        matches!(s.object(slot).combat(), CombatRole::Blocking { attackers, .. } if attackers.is_multiple())
            && !done.contains(slot)
            && assigns_now(s, slot)
            && !power(s, slot).is_zero()
    })
}

pub(super) fn recipients<L: Layout>(s: &State<L>, source: L::Slot) -> Bitboard<L::Slot> {
    match s.object(source).combat() {
        CombatRole::Blocking { attackers, .. } => attackers.iter().collect(),
        CombatRole::Attacking { .. } => blockers_of(s, source),
        CombatRole::None => Bitboard::EMPTY,
    }
}

fn lethal_targets<L: Layout>(source: L::Slot, lethal: &[LethalAssignment<L>]) -> Bitboard<L::Slot> {
    lethal
        .iter()
        .filter_map(|pick| (pick.source == source).then_some(pick.target))
        .collect()
}

/// A division in progress: the recipients picked for lethal damage, those not yet picked, and
/// the damage the source has left once each picked one is assigned lethal damage.
fn division<L: Layout>(
    s: &State<L>,
    source: L::Slot,
    lethal: &[LethalAssignment<L>],
    deathtouch: bool,
) -> (Bitboard<L::Slot>, Bitboard<L::Slot>, u64) {
    let killed = lethal_targets(source, lethal);
    let spent: u64 = killed.sum(|slot| lethal_damage(s, slot, deathtouch).to_u64());
    let left = power(s, source).to_u64() - spent;
    (killed, recipients(s, source) & !killed, left)
}

/// Turns face up each face-down creature that would assign combat damage in this step and is
/// turned face up as it would ([`crate::objects::face_down::before_use`]), before any
/// creature assigns: it then assigns damage equal to its power face up (see CR 510.1a). Out
/// of line: only a game with face-down permanents comes here.
#[cold]
#[inline(never)]
fn turn_up_assigners<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    let mut i = 0;
    while let Some(&slot) = s.battlefield().get(i) {
        if assigns_now(s, slot) && !power(s, slot).is_zero() {
            crate::objects::face_down::before_use(s, t, sink, slot)?;
        }
        i += 1;
    }
    Ok(())
}

/// Records the first-step participants before any damage changes the battlefield. If every
/// assignment is determined, deals the damage immediately (CR 510.1 and CR 510.2).
pub fn begin_damage<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    if t.can(Capability::Morph) {
        turn_up_assigners(s, t, sink)?;
    }
    if s.turn().step() == TurnStep::FirstStrikeDamage {
        for i in 0..s.battlefield().len() {
            let slot = s.battlefield()[i];
            if assigns_now(s, slot) {
                let permanent = s.permanent_at(slot).expect("a combat damage dealer");
                s.mark_struck_first(permanent);
            }
        }
    }
    if t.can(Capability::Banding) && banding::affects_damage(s, t) {
        return exact_damage::begin(s, t, sink);
    }
    if let Some(source) = next_division(s, t, Bitboard::EMPTY) {
        s.ask(Pending::CombatDamage {
            source,
            done: Bitboard::EMPTY,
            lethal: Default::default(),
        });
        Ok(())
    } else {
        deal(s, t, sink, assign(s, &[])?.as_slice())
    }
}

/// The next lethal recipient, or done if the remaining damage can be assigned without adding
/// one. Picks represent which creatures receive lethal damage from this source. They cannot
/// express different nonlethal splits or overkill, including damage from several sources that
/// adds up to lethal or changes what other creatures can trample over. Those cases need amounts
/// when the split changes the outcome. Combats with banding use exact amounts
/// (see [`exact_damage`]).
///
/// Out of line: only a creature blocked by several creatures, or blocking several, asks this,
/// and inlined it adds to `questions::decision`, which builds every other decision too.
#[cold]
#[inline(never)]
pub(crate) fn division_decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    source: L::Slot,
    lethal_picks: &[LethalAssignment<L>],
) -> Result<Decision<L>, Full> {
    let deathtouch = has(s, source, Keywords::DEATHTOUCH);
    let (killed, unpicked, left) = division(s, source, lethal_picks, deathtouch);
    let cost = |slot| lethal_damage(s, slot, deathtouch).to_u64();
    let absorbable: u64 = unpicked.sum(|slot| cost(slot) - 1);
    let mut list: L::Queue<Opt<L>, OPTIONS> = Default::default();
    if !killed.is_empty() || left <= absorbable {
        list.push(Opt::Done)?;
    }
    let more = unpicked.filter(|slot| cost(slot) <= left);
    Candidates::<L>::extend_options(&mut list, collapse(s, more), |out, slot| {
        out.push(Opt::Lethal(slot))
    })?;
    let player = assigner(s, t, source);
    Ok(Decision {
        player,
        decider: player,
        kind: DecisionKind::DamageDivision,
        candidates: Candidates::Options(list),
        prompt: Prompt::new(Purpose::CombatDamage),
        about: Bitboard::single(source),
        filter: None,
    })
}

/// The smart-stop recommendation for the next pick. Prefer killing more creatures by taking
/// the cheapest lethal assignment first, breaking ties by power. The pick can be silent if it
/// is the only distinct lethal pick or all killable recipients fit.
pub fn preferred_damage<L: Layout>(s: &State<L>, d: &Decision<L>) -> Option<(Choice, bool)> {
    let Pending::CombatDamage {
        source,
        lethal: chosen,
        ..
    } = s.pending()
    else {
        return None;
    };
    let Candidates::Options(options) = &d.candidates else {
        return None;
    };
    let deathtouch = has(s, *source, Keywords::DEATHTOUCH);
    let (_, unpicked, left) = division(s, *source, chosen.as_slice(), deathtouch);
    let cost: u64 = unpicked.sum(|slot| {
        let cost = lethal_damage(s, slot, deathtouch).to_u64();
        if cost <= left { cost } else { 0 }
    });
    let picks = options.iter().enumerate().filter_map(|(i, option)| {
        let Opt::Lethal(slot) = *option else {
            return None;
        };
        Some((
            Choice(u16::try_from(i).expect("at most one lethal choice per recipient")),
            lethal_damage(s, slot, deathtouch),
            s.derived(slot).power,
        ))
    });
    let unambiguous = cost <= left || picks.clone().count() == 1;
    picks
        .min_by_key(|&(_, cost, power)| (cost, std::cmp::Reverse(power)))
        .map(|(pick, _, _)| (pick, unambiguous))
}

/// Applies a pick and deals the damage once every division is made.
pub fn divide<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    opt: Opt<L>,
) -> Result<(), Full> {
    if let Pending::ExactCombatDamage(dividing) = s.pending() {
        return exact_damage::answer(s, t, sink, dividing.clone(), opt);
    }
    let Pending::CombatDamage {
        mut source,
        mut done,
        mut lethal,
    } = s.pending().clone()
    else {
        unreachable!("a damage division without its pending state");
    };
    if let Opt::Lethal(target) = opt {
        lethal.push(LethalAssignment { source, target })?;
    } else {
        done.insert(source);
        let Some(next) = next_division(s, t, done) else {
            s.settle_question();
            return deal(s, t, sink, assign(s, lethal.as_slice())?.as_slice());
        };
        source = next;
    }
    s.ask(Pending::CombatDamage {
        source,
        done,
        lethal,
    });
    Ok(())
}

/// One assignment of combat damage. `to` is `None` only in the default a fixed queue fills with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Assignment<L: Layout = Small> {
    source: ObjectRef<L>,
    to: Option<Recipient<L>>,
    amount: L::Count,
    /// Snapshot of the source's stack multiplicity when combat damage was assigned (CR 510.2),
    /// so simultaneous damage to a stacked creature does not alter its own outgoing damage.
    source_mult: L::Multiplicity,
}

/// Deals the combat damage assigned in this step.
///
/// [CR 510.2](https://yawgatog.com/resources/magic-rules/#R5102): "Second, all combat damage that's
/// been assigned is dealt simultaneously." Every assignment is made from the creatures as they are
/// before any damage is dealt, and the events of the damage are kept as one group. Damage to a
/// player is the life they lose (see CR 120.3a), in the one event. Since the damage is
/// simultaneous, a permanent's shield counters prevent all of it and lose one counter
/// ([`deal_keeping`]).
fn deal<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    assigned: &[Assignment<L>],
) -> Result<(), Full> {
    // Only a game with a card that triggers on being dealt damage keeps each recipient's total,
    // and only one with a card that triggers on gaining life keeps each source's lifelink.
    if t.listens_anywhere().intersects(KEPT) {
        return deal_totalled(s, t, sink, assigned);
    }
    deal_keeping(s, t, sink, assigned, &mut ())
}

/// The events whose triggers [`deal_totalled`] keeps the step's damage for.
const KEPT: Listens =
    Listens::event(EventKind::DealtDamage).union(Listens::event(EventKind::LifeGained));

/// [`deal`] in a game with a card that triggers on being dealt damage or on gaining life: out
/// of line, since it keeps each recipient's total and each lifelink source's damage, which a
/// game without one never reads.
#[cold]
#[inline(never)]
fn deal_totalled<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    assigned: &[Assignment<L>],
) -> Result<(), Full> {
    let mut kept = Totals {
        totals: CombatTotals::<L>::default(),
        gains: t
            .listens_anywhere()
            .hears(EventKind::LifeGained)
            .then(Lifelinks::<L>::default),
    };
    deal_keeping(s, t, sink, assigned, &mut kept)
}

/// What [`deal`] keeps of the damage as it deals it, beyond its events: nothing, or each
/// recipient's total for the triggers that count each recipient once, and each lifelink
/// source's damage for the triggers that count each life gain event once.
trait Tally<L: Layout> {
    /// Notes that `source` dealt `amount` damage to `to`, after prevention and replacement.
    fn add(&mut self, source: ObjectRef<L>, to: Recipient<L>, amount: L::Count)
    -> Result<(), Full>;
    /// Whether the lifelink of the damage is gained once for each source, after all of it is
    /// dealt ([`Tally::gain`]), rather than as each assignment's damage is dealt.
    fn keeps_lifelink(&self) -> bool;
    /// Notes that `source`, whose lifelink gives `controller` life, dealt `amount` damage.
    fn lifelink(
        &mut self,
        source: ObjectRef<L>,
        controller: Seat,
        amount: L::Count,
    ) -> Result<(), Full>;
    /// Gains the life the kept lifelink gives, once for each source.
    fn gain(&self, game: &mut Game<'_, L>) -> Result<(), Full>;
    /// Offers what was kept to the triggers, once all the damage is dealt.
    fn offer(&self, s: &mut State<L>, t: &GameTable) -> Result<(), Full>;
}

impl<L: Layout> Tally<L> for () {
    #[inline]
    fn add(&mut self, _: ObjectRef<L>, _: Recipient<L>, _: L::Count) -> Result<(), Full> {
        Ok(())
    }

    #[inline]
    fn keeps_lifelink(&self) -> bool {
        false
    }

    #[inline]
    fn lifelink(&mut self, _: ObjectRef<L>, _: Seat, _: L::Count) -> Result<(), Full> {
        Ok(())
    }

    #[inline]
    fn gain(&self, _: &mut Game<'_, L>) -> Result<(), Full> {
        Ok(())
    }

    #[inline]
    fn offer(&self, _: &mut State<L>, _: &GameTable) -> Result<(), Full> {
        Ok(())
    }
}

/// Each lifelink source of a step's combat damage, the player it gives life to, and how much
/// damage it dealt in all. A game with more sources than `Small` holds continues in `Large`.
type Lifelinks<L> = <L as Layout>::Queue<(ObjectRef<L>, Seat, <L as Layout>::Count), 64>;

/// Each recipient's total of a step's combat damage, and each lifelink source's damage when a
/// card triggers on gaining life.
struct Totals<L: Layout> {
    totals: CombatTotals<L>,
    gains: Option<Lifelinks<L>>,
}

impl<L: Layout> Tally<L> for Totals<L> {
    fn add(
        &mut self,
        source: ObjectRef<L>,
        to: Recipient<L>,
        amount: L::Count,
    ) -> Result<(), Full> {
        add_combat_dealt(&mut self.totals, source, to, amount)
    }

    fn keeps_lifelink(&self) -> bool {
        self.gains.is_some()
    }

    fn lifelink(
        &mut self,
        source: ObjectRef<L>,
        controller: Seat,
        amount: L::Count,
    ) -> Result<(), Full> {
        let Some(gains) = &mut self.gains else {
            return Ok(());
        };
        if let Some(gain) = gains
            .as_mut_slice()
            .iter_mut()
            .find(|(from, _, _)| *from == source)
        {
            gain.2 = gain.2.checked_add(amount).ok_or_else(Full::here)?;
            return Ok(());
        }
        gains.push((source, controller, amount))
    }

    /// Damage dealt by a source with lifelink makes its controller gain that much life
    /// (see CR 702.15b), and each source is a separate life gain event (see CR 702.15e). So a
    /// source that dealt damage to several recipients gains life once, for all of it.
    fn gain(&self, game: &mut Game<'_, L>) -> Result<(), Full> {
        for &(_, controller, amount) in self.gains.iter().flat_map(|gains| gains.iter()) {
            life::gain(game, controller, amount.to_layout().ok_or_else(Full::here)?)?;
        }
        Ok(())
    }

    fn offer(&self, s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
        match_combat_dealt(s, t, &self.totals)
    }
}

/// Deals the combat damage `assigned`, keeping what `tally` keeps of it.
#[inline]
fn deal_keeping<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    assigned: &[Assignment<L>],
    tally: &mut impl Tally<L>,
) -> Result<(), Full> {
    // Only a game with a card that listens for the batch keeps who was dealt damage by whom.
    let batches = t.listens_anywhere().hears(EventKind::CombatDamageBatch);
    let keeps_lifelink = tally.keeps_lifelink();
    let lost_before = life_lost::before(s, t);
    let mut dealt_to: PerPlayer<L, Bitboard<L::Slot>> = Table::filled(Bitboard::EMPTY);
    // The permanents whose shield counters' prevention effect has removed a counter in this
    // step. It is one prevention effect (see [CR 122.1c]): "One or more shield counters on a
    // permanent create a single replacement effect and a single prevention effect", so the
    // simultaneous damage of several sources (two blockers) is all prevented and one counter
    // comes off.
    //
    // [CR 122.1c]: https://yawgatog.com/resources/magic-rules/#R1221c
    let mut shielded = Bitboard::<L::Slot>::EMPTY;
    let shields = t.can(Capability::CounterReplacements);
    sink.together();
    let dealt = assigned.iter().try_for_each(|a| {
        let Some(to) = a.to else { return Ok(()) };
        let game = &mut Game::new(s, t, sink);
        let was = shields && matches!(to, Recipient::Permanent(r) if shielded.contains(r.slot));
        let (amount, to, now, lifelink) = match (
            L::Multiplicity::SUPPORTED && a.source_mult.get() > 1,
            keeps_lifelink,
        ) {
            (true, false) => damage::dealt_stacked::<L, true>(
                game,
                a.source,
                to,
                a.amount,
                a.source_mult.get(),
                true,
                was,
            )?,
            (true, true) => damage::dealt_stacked::<L, false>(
                game,
                a.source,
                to,
                a.amount,
                a.source_mult.get(),
                true,
                was,
            )?,
            (false, false) => {
                damage::dealt_gaining::<L, true>(game, a.source, to, a.amount, true, was)?
            }
            (false, true) => {
                damage::dealt_gaining::<L, false>(game, a.source, to, a.amount, true, was)?
            }
        };
        if shields
            && now
            && let Recipient::Permanent(r) = to
        {
            shielded.insert(r.slot);
        }
        tally.add(a.source, to, amount)?;
        if let Some(controller) = lifelink {
            tally.lifelink(a.source, controller, amount)?;
        }
        if batches
            && !amount.is_zero()
            && let Recipient::Player(player) = to
        {
            dealt_to[player.index()].insert(a.source.slot);
        }
        Ok(())
    });
    let dealt = dealt.and_then(|()| tally.gain(&mut Game::new(s, t, sink)));
    sink.apart();
    dealt?;
    tally.offer(s, t)?;
    if let Some(before) = lost_before {
        life_lost::announce(s, t, &before)?;
    }
    if batches {
        batch::announce(s, t, sink, &dealt_to)?;
    }
    Ok(())
}

/// The combat damage of this step, including the players' lethal assignments.
fn assign<L: Layout>(
    s: &State<L>,
    lethal: &[LethalAssignment<L>],
) -> Result<L::Queue<Assignment<L>, 128>, Full> {
    let mut assigned: L::Queue<Assignment<L>, 128> = Default::default();
    for &slot in s.battlefield() {
        if !assigns_now(s, slot) {
            continue;
        }
        let amount = power(s, slot);
        if amount.is_zero() {
            continue;
        }
        let o = s.object(slot);
        let source = s.object_ref(slot);
        let source_mult = if L::Multiplicity::SUPPORTED {
            L::Multiplicity::of(s.multiplicity(slot)).expect("non-zero stack multiplicity")
        } else {
            L::Multiplicity::ONE
        };
        let mut push = |to: Recipient<L>, amount: L::Count| {
            assigned.push(Assignment {
                source,
                to: Some(to),
                amount,
                source_mult,
            })
        };
        match o.combat() {
            // CR 510.1d: "If it’s blocking exactly one creature, it assigns all its combat
            // damage to that creature." With several attackers it divides its damage among them.
            CombatRole::Blocking { attackers, .. } => {
                if attackers.is_multiple() {
                    let (divided, _) = divide_among(
                        s,
                        attackers.iter().collect(),
                        amount,
                        false,
                        has(s, slot, Keywords::DEATHTOUCH),
                        lethal_targets(slot, lethal),
                    );
                    for &(other, n) in divided.iter() {
                        push(Recipient::Permanent(s.object_ref(other)), n)?;
                    }
                } else if let Some(other) = attackers.first() {
                    push(Recipient::Permanent(s.object_ref(other)), amount)?;
                }
            }
            CombatRole::Attacking {
                blocked: true,
                target,
                ..
            } => {
                let blockers = blockers_of(s, slot);
                let trample = has(s, slot, Keywords::TRAMPLE);
                let excess = if let Some(blocker) = blockers.sole() {
                    let n = if trample {
                        lethal_damage(s, blocker, has(s, slot, Keywords::DEATHTOUCH)).min(amount)
                    } else {
                        amount
                    };
                    push(Recipient::Permanent(s.object_ref(blocker)), n)?;
                    amount - n
                } else {
                    let (divided, excess) = divide_among(
                        s,
                        blockers,
                        amount,
                        trample,
                        has(s, slot, Keywords::DEATHTOUCH),
                        lethal_targets(slot, lethal),
                    );
                    for &(other, n) in divided.iter() {
                        push(Recipient::Permanent(s.object_ref(other)), n)?;
                    }
                    excess
                };
                if let Some(to) = attacked(s, *target)
                    && !excess.is_zero()
                {
                    push(to, excess)?;
                }
            }
            // CR 510.1b: "An unblocked creature assigns its combat damage to the player,
            // planeswalker, or battle it's attacking. If it isn't currently attacking anything
            // (if, for example, it was attacking a planeswalker that has left the
            // battlefield), it assigns no combat damage."
            CombatRole::Attacking { target, .. } => {
                if let Some(to) = attacked(s, *target) {
                    push(to, amount)?;
                }
            }
            CombatRole::None => {}
        }
    }
    Ok(assigned)
}

type Shares<L> = <L as Layout>::Queue<(<L as Layout>::Slot, <L as Layout>::Count), BATTLEFIELD>;

/// Assigns lethal damage to the chosen creatures and distributes any remainder in battlefield
/// order. Slots reflect the deal and shuffles, so ordering by slot would make the outcome depend
/// on the seed. Each recipient gets at most one entry, so the queue fits every recipient.
///
/// An attacker with trample ([CR 702.19b]) assigns what is left once every blocker is assigned
/// lethal damage to what it attacks, a lone blocker taking lethal damage only: "Once all those
/// blocking creatures are assigned lethal damage, any excess damage is assigned as its
/// controller chooses among those blocking creatures and the player, planeswalker, or battle the
/// creature is attacking." Of those choices only the most to what it attacks is offered:
/// damage over lethal on a blocker changes nothing that the cards of the pool read. With no
/// blocker left, it all goes to what it attacks ([CR 702.19d]): "If an attacking creature with
/// trample or trample over planeswalkers is blocked, but there are no creatures blocking it when
/// damage is assigned, its damage is assigned to the defending player and/or planeswalker as
/// though all blocking creatures have been assigned lethal damage."
///
/// [CR 702.19b]: https://yawgatog.com/resources/magic-rules/#R70219b
/// [CR 702.19d]: https://yawgatog.com/resources/magic-rules/#R70219d
fn divide_among<L: Layout>(
    s: &State<L>,
    recipients: Bitboard<L::Slot>,
    mut left: L::Count,
    trample: bool,
    deathtouch: bool,
    killed: Bitboard<L::Slot>,
) -> (Shares<L>, L::Count) {
    let mut out: Shares<L> = Default::default();
    let entered = |set: Bitboard<L::Slot>| {
        s.battlefield()
            .iter()
            .copied()
            .filter(move |&b| set.contains(b))
    };
    for b in entered(killed) {
        let n = lethal_damage(s, b, deathtouch).min(left);
        left -= n;
        out.push_bounded((b, n));
    }
    if trample && killed == recipients {
        return (out, left);
    }
    if let Some(first) = out.as_mut_slice().first_mut() {
        first.1 += left;
        return (out, L::Count::ZERO);
    }
    for b in entered(recipients & !killed) {
        let n = (lethal_damage(s, b, deathtouch) - L::Count::ONE).min(left);
        left -= n;
        if !n.is_zero() {
            out.push_bounded((b, n));
        }
    }
    (out, L::Count::ZERO)
}
