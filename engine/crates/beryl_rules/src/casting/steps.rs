//! The steps of casting a spell (CR 601.2a to 601.2i) and activating an ability (CR 602.2a), in
//! order: announce, targets, pay, and the spell becomes cast.
//!
//! Implements: CR 702.37c, CR 708.4

use beryl_kernel::reference::Graveyard;

use crate::bitboard::Bitboard;
use crate::card::{
    CastingIx, CastingOption, FaceIx, ObjectAbility, Part, Prompt, Purpose, SpecIx, TargetSpec,
};
use crate::decision::{Candidates, Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::keywords::flashback;
use crate::layout::{Layout, Queue, UnsignedNumber as _, index};
use crate::mana;
use crate::profile::Payment;
use crate::replacement::event::{self, Event, EventKind, Reason, Sink};
use crate::stack::trigger;
use crate::state::{
    AbilityRef, CastKind, CastStep, Casting, Count, Pending, StackEntry, StackItem, State, Target,
    Tracker, Zone,
};
use crate::table::{Capability, GameTable};

use super::costs::{spent_by_entry, total_cost, x_range_start};
use super::divide;
use super::graveyard;
use super::mana_payment;
use super::parts;
use super::phyrexian;
use super::replicate;
use super::spent;
use super::start;
use super::targets::{target_candidates, target_options};
use super::timing::activated;

/// Begins casting a spell: moves it to the stack and starts the machine.
///
/// [CR 601.2a](https://yawgatog.com/resources/magic-rules/#R6012a): "To propose the casting of
/// a spell, a player first moves that card ... from where it is to the stack. It becomes the
/// topmost object on the stack. ... and that player becomes its controller."
///
/// See [CR 712.8b](https://yawgatog.com/resources/magic-rules/#R7128b): "A player casting a modal
/// double-faced card ... chooses which face they are casting before putting it onto the
/// stack." See [CR 716.3b]: "While on the stack as an Adventure, the spell has only its
/// alternative characteristics."
///
/// [CR 716.3b]: https://yawgatog.com/resources/magic-rules/#R7163b
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face being cast (see CR 709.3b)"
)]
pub(crate) fn begin_cast<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    option: Opt<L>,
    resolving: Option<bool>,
) -> Result<(), Full> {
    let Opt::Cast { slot, face, costs } = option else {
        unreachable!("a cast option");
    };
    let from = s.object(slot).zone();
    let (escaped, printed_flashback) = if from == Zone::Graveyard && !costs.is_empty() {
        let cast_face = s.copiable(slot).turned(t, face).face(t);
        (
            costs.pays_escape(cast_face),
            costs.pays_printed_flashback(cast_face),
        )
    } else {
        (false, false)
    };
    let self_cast = if from == Zone::Graveyard && t.can(Capability::GraveyardCasts) {
        super::legal::self_graveyard_permission(
            s,
            t,
            player,
            slot,
            s.copiable(slot).turned(t, face).face(t),
        )
    } else {
        None
    };
    // An immediate cast uses the resolving effect's permission (see CR 608.2g).
    // A cast for escape or a printed flashback cost uses its own alternative cost (see
    // CR 118.9a), so a flashback permission the card also has does nothing to it.
    let own_cost = escaped || printed_flashback;
    let permission = if resolving.is_none() && !own_cost {
        start::permission(s, player, slot, face)
    } else {
        None
    };
    if cfg!(debug_assertions)
        && resolving.is_none()
        && permission.is_none()
        && !own_cost
        && let Some(ability) = self_cast
    {
        crate::coverage::hit(ability);
    }
    if cfg!(debug_assertions) && escaped {
        if costs.escapes() {
            hit_escape(s, t, slot);
        } else {
            let face = s.copiable(slot).turned(t, face).face(t);
            if let Some(ability) = face.abilities.iter().find(|ability| ability.is_escape()) {
                crate::coverage::hit(ability);
            }
        }
    }
    // CR 702.37c: "Put it onto the stack (as a face-down spell with the same characteristics)".
    // CR 708.4: "Objects that are cast face down are turned face down before they are put
    // onto the stack". The stack record carries only the public characteristics.
    let down = (face == FaceIx::DOWN).then(|| s.who_knows(slot));
    // The player who casts a card from a shared library or graveyard takes it.
    event::move_one_by(s, t, sink, player, slot, Zone::Stack, Reason::Cast)?;
    let card = if let Some(knew) = down {
        if from == Zone::Hand {
            s.hide_choice_from_hand(slot);
            s.look(sink, player, Bitboard::single(slot));
        } else {
            for opponent in s
                .players()
                .filter(|p| p != player && !knew.contains(p))
                .in_seat_order()
            {
                s.forget(opponent, slot);
            }
        }
        t.face_down_copy::<L>()
    } else {
        s.definition(slot).record(t).0
    };
    let spell = s
        .spell(s.object_ref(slot))
        .expect("a card just put on the stack");
    s.become_spell(spell, face, player);
    if face == FaceIx::BACK && s.object(slot).is_token() {
        s.set_prepare_spell_owner(spell, player);
    }
    s.put_on_stack(
        sink,
        StackEntry::new(StackItem::Spell {
            object: spell.into(),
            controller: player,
            card,
            face,
            costs,
        }),
    )?;
    if let Some(permission) = permission {
        start::begin_on_spell(s, spell, permission)?;
    }
    if printed_flashback {
        flashback::begin_printed(s, spell, top(s).card())?;
    }
    // A permission's "without paying its mana cost" is an alternative cost (see CR 118.9), and
    // so is the one a rule change gives ([`Castings::FREE`]).
    let free =
        resolving.unwrap_or(false) || permission.is_some_and(|p| p.terms.free) || costs.is_free();
    let def_face = t.def(card).face(face);
    let kind = CastKind::Spell {
        free,
        resolving: resolving.is_some(),
    };
    let step = if x_range_start(def_face, costs, free).is_some() {
        super::modal::before_x(t, top(s))
    } else {
        phyrexian::after_x(s, t, top(s), free)
    };
    let mut c = Casting {
        from,
        from_graveyard_permission: resolving.is_none()
            && permission.is_none()
            && !own_cost
            && self_cast.is_none()
            && from == Zone::Graveyard
            && t.can(Capability::CastsFromGraveyard),
        ..Casting::new(player, kind, step)
    };
    settle_optional_payment(s, t, &mut c)?;
    advance(s, t, sink, c)
}

/// Notes that the static ability that gives the card in `slot` escape did what it says, as the
/// card is cast for it ([`crate::coverage`]).
#[allow(
    clippy::disallowed_methods,
    reason = "marks the escape ability covered, by its place on the granting permanent's face"
)]
fn hit_escape<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) {
    if let Some(card) = s.card_in(s.object_ref(slot), Graveyard)
        && let Some(reach) = s.escape_from(t, card)
    {
        let face = s.definition(reach.source).face(t);
        crate::coverage::hit(&face.abilities[usize::from(reach.ability)]);
    }
}

/// Begins activating an ability: puts it on the stack and starts the machine.
///
/// [CR 602.2a](https://yawgatog.com/resources/magic-rules/#R6022a): "That ability is created
/// on the stack as an object that's not a card. It becomes the topmost object on the stack.
/// ... Its controller is the player who activated the ability."
#[allow(
    clippy::disallowed_methods,
    reason = "reads an activated ability by its place on the face `activated` names"
)]
pub(crate) fn begin_activate<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    slot: L::Slot,
    ability: ObjectAbility,
) -> Result<(), Full> {
    let slot = crate::zones::tokens::stack::split_one(s, slot)?;
    let (source, index) = activated(s, t, slot, ability).expect("an ability offered");
    let a = source.face(t).ability(index);
    let (card, face) = source.record(t);
    if a.is_once_each_turn() && t.can(Capability::AbilityUsedThisTurn) {
        s.mark_ability_used(slot, index.number())?;
    }
    if a.is_loyalty()
        && let Some(permanent) = s.permanent_at(slot)
    {
        s.track(t, Tracker::LoyaltyActivated, permanent);
    }
    let words = s.ability_words(slot, ability);
    let captured = s.capture_ability_words(words)?;
    s.put_on_stack_with_words(
        sink,
        StackEntry::new(StackItem::Activated {
            of: AbilityRef {
                source: Some(s.object_ref(slot)),
                card,
                face,
                ability: index,
                controller: player.into(),
            },
        }),
        Some(captured),
    )?;
    let step = if a.cost().mana.x > 0 {
        CastStep::X
    } else if t.can(Capability::Phyrexian) && a.cost().mana.phyrexian() > 0 {
        CastStep::Phyrexian
    } else {
        CastStep::TargetCount
    };
    let mut c = Casting::new(player, CastKind::Activation, step);
    if matches!(c.step, CastStep::Phyrexian) {
        phyrexian::settle(s, t, &mut c)?;
    }
    advance(s, t, sink, c)
}

/// Advances past a payment choice when it has only one answer.
#[inline]
fn settle_optional_payment<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &mut Casting<L>,
) -> Result<(), Full> {
    match c.step {
        CastStep::Phyrexian => phyrexian::settle(s, t, c),
        CastStep::Replicate { .. } => replicate::settle(s, t, c),
        CastStep::X
        | CastStep::TargetCount
        | CastStep::Target { .. }
        | CastStep::Plan
        | CastStep::Manual { .. }
        | CastStep::Objects(_)
        | CastStep::Outlet { .. }
        | CastStep::Modes(_)
        | CastStep::DivideDamage { .. } => Ok(()),
    }
}

/// The entry of the spell or ability being cast, the top of the stack. Callers borrow it
/// rather than copy it: casting asks for it at every step, and the derived `Clone` of the
/// generic [`StackEntry`] copies field by field.
pub(super) fn top<L: Layout>(s: &State<L>) -> &StackEntry<L> {
    s.stack().last().expect("the spell or ability being cast")
}

/// The target specs of the spell or ability being cast.
pub(super) fn target_spec<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    spec: SpecIx,
) -> Option<&'static TargetSpec> {
    match entry.ability_in(t)?.targets_or_modes() {
        Ok(specs) => specs.get(spec.index()),
        Err(modal) => super::modal::target(s, modal, entry, spec),
    }
}

/// Moves the machine on to its next question, or finishes.
pub(super) fn advance<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut c: Casting<L>,
) -> Result<(), Full> {
    loop {
        match c.step {
            CastStep::X
            | CastStep::Phyrexian
            | CastStep::Replicate { .. }
            | CastStep::Modes(_)
            | CastStep::DivideDamage { .. }
            | CastStep::Plan
            | CastStep::Manual { .. }
            | CastStep::Objects(_)
            | CastStep::Outlet { .. } => {
                break;
            }
            CastStep::TargetCount | CastStep::Target { .. } => {
                let entry = top(s);
                let Some(spec) = target_spec(s, t, entry, c.spec) else {
                    if t.can(Capability::DividesDamage)
                        && let Some(step) = divide::first(s, t, entry, 0)
                    {
                        c.step = step;
                        break;
                    }
                    return finish_announcing(s, t, sink, c);
                };
                if c.step == CastStep::TargetCount {
                    // CR 601.2c: "If the spell has a variable number of targets, the player
                    // announces how many targets they will choose before they announce those
                    // targets."
                    if spec.optional {
                        break;
                    }
                    c.step = CastStep::Target { left: spec.count };
                }
                if c.step != (CastStep::Target { left: 0 }) {
                    break;
                }
                c.spec = c.spec.next();
                c.step = CastStep::TargetCount;
            }
        }
    }
    s.ask(Pending::Casting(c));
    Ok(())
}

/// Finishes the announcement before payment, or puts a fully announced trigger on the stack
/// (see CR 601.2d and see CR 603.3d).
#[inline]
pub(super) fn finish_announcing<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    c: Casting<L>,
) -> Result<(), Full> {
    if !c.triggered() {
        return begin_payment(s, t, sink, c);
    }
    let event = ability_event(top(s));
    s.settle_question();
    sink.push(event);
    if t.listens_anywhere().hears(EventKind::Targeted) {
        targeted(s, t)?;
    }
    Ok(())
}

/// Turns to paying the total cost, once everything is announced: an ability's parts that are
/// not mana and then its mana, or a spell's mana, with any cards delve exiles for it, and
/// then its parts ([`parts::pay`] says why in that order).
///
/// [CR 601.2h](https://yawgatog.com/resources/magic-rules/#R6012h): "The player pays the
/// total cost."
fn begin_payment<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    c: Casting<L>,
) -> Result<(), Full> {
    if c.kind == CastKind::Activation {
        return if parts::mana_before_parts(s, t) {
            parts::pay_substitutes(s, t, sink, c)
        } else {
            parts::pay(s, t, sink, c, 0)
        };
    }
    // A game whose cards have no delve, convoke or improvise pays a spell's mana alone.
    if t.can(Capability::PaysWithObjects) {
        return parts::pay_substitutes(s, t, sink, c);
    }
    pay_mana(s, t, sink, c)
}

/// Pays the mana of the total cost by plan. At priority, the manual profile instead pays
/// one source at a time. A cast during resolution uses the solver even under that profile,
/// so it can pay within the enclosing transaction.
pub(super) fn pay_mana<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut c: Casting<L>,
) -> Result<(), Full> {
    let entry = top(s);
    let cost = total_cost(s, t, entry, &c)?;
    if cost.is_zero() {
        if cfg!(debug_assertions) && parts::forbids_mana(t, entry) {
            parts::hit_spending_prohibition(t, entry);
        }
        return after_mana(s, t, sink, c);
    }
    debug_assert!(
        !parts::forbids_mana(t, entry),
        "this spell may spend only zero mana"
    );
    match s.profile().payment {
        Payment::Manual if !c.resolving() => {
            c.step = CastStep::Manual { remaining: cost };
            s.ask(Pending::Casting(c));
            Ok(())
        }
        payment @ (Payment::Manual | Payment::KeepMostPayable | Payment::Greedy) => {
            if super::outlets::offered(s, t, c.player) {
                return super::outlets::pay_mana(s, t, sink, c, cost, payment);
            }
            let mut matched = cost;
            let plans =
                mana_payment::plans(s, t, sink, entry, &mut matched, payment == Payment::Greedy)?;
            debug_assert!(!plans.is_empty(), "a spell offered is payable");
            if plans.len() > 1 || crate::turn::stops::asks_payment(s, c.player) {
                c.step = CastStep::Plan;
                s.ask(Pending::Casting(c));
                return Ok(());
            }
            if let Some(plan) = plans.get(0) {
                let paying = mana::Paying::entry(s, t, entry);
                let exclude = spent_by_entry(t, entry);
                let spent = mana::pay(s, t, sink, c.player, matched, exclude, plan, paying)?;
                spent::record(s, t, &c, spent)?;
            }
            after_mana(s, t, sink, c)
        }
    }
}

/// Mana production and spending have completed before a spell's caster chooses the objects
/// its other parts take.
/// [CR 601.2g](https://yawgatog.com/resources/magic-rules/#R6012g): "Mana abilities must be
/// activated before costs are paid." CR 601.2h permits spending that mana before exiling
/// cards; it does not permit activating mana abilities after paying the exile cost. Keeping
/// the unfinished cast pending also keeps session cancellation valid.
pub(super) fn after_mana<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    c: Casting<L>,
) -> Result<(), Full> {
    match c.kind {
        CastKind::Spell { .. } => parts::pay(s, t, sink, c, 0),
        CastKind::Activation if parts::mana_before_parts(s, t) => parts::pay(s, t, sink, c, 0),
        CastKind::Activation => {
            parts::pay_removing_source(s, t, sink)?;
            finish(s, t, sink, c)
        }
        CastKind::Trigger => finish(s, t, sink, c),
    }
}

#[cold]
#[inline(never)]
fn count_spell<L: Layout>(s: &mut State<L>, t: &GameTable, controller: Seat) -> Result<(), Full> {
    s.count(t, Count::SpellsCast, controller)?;
    s.record_spell_cast_game(t, controller)
}

/// The spell becomes cast, or the ability activated.
///
/// [CR 601.2i](https://yawgatog.com/resources/magic-rules/#R6012i): "Any abilities that
/// trigger when a spell is cast or put onto the stack trigger at this time. If the spell's
/// controller had priority before casting it, they get priority." see CR 608.2g: after a spell
/// cast during a resolution, "no player receives priority". The enclosing resolution
/// continues and gives priority when it finishes (see CR 117.3b).
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face being cast (see CR 709.3b)"
)]
pub(super) fn finish<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    c: Casting<L>,
) -> Result<(), Full> {
    s.settle_question();
    if !c.resolving() {
        s.give_priority(c.player);
    }
    // The spell is counted as it becomes cast, before its cast triggers anything (CR 601.2i),
    // so an ability that triggers on the cast and counts the spells cast this turn counts it.
    if t.can_either(Capability::SpellsCast, Capability::SpellsCastThisGame)
        && let StackItem::Spell { controller, .. } = top(s).item
    {
        count_spell(s, t, controller)?;
    }
    if c.from_graveyard_permission
        && let StackItem::Spell { card, face, .. } = top(s).item
    {
        let x = top(s).x;
        graveyard::use_permission(s, t, c.player, t.def(card).face(face), x.to_u8_saturating())?;
    }
    let entry = top(s);
    if let StackItem::Spell {
        object: spell,
        controller,
        card,
        face,
        costs,
    } = entry.item
    {
        if face == FaceIx::DOWN
            && cfg!(debug_assertions)
            && let Some(def) = s.card_def(t, spell.slot)
        {
            for option in def
                .front()
                .casting
                .iter()
                .filter(|o| matches!(o, CastingOption::Morph(_)))
            {
                crate::coverage::hit(option);
            }
        }
        let characteristics = t.def(card).face(face);
        for (option, i) in characteristics.casting.iter().zip(0..) {
            if costs.contains(CastingIx::new(i))
                || (c.replicates > 0 && matches!(option, CastingOption::Replicate(_)))
            {
                crate::coverage::hit(option);
            }
        }
        let cast = Event::Cast {
            spell,
            controller,
            targets: entry.targets.clone(),
            x: entry.x,
            costs,
            flashback: flashback::paid(s, spell),
            from: c.from,
            replicates: c.replicates,
        };
        if face == FaceIx::BACK
            && let Some(source) = s.prepare_source(spell.slot)
        {
            // See CR 723.3c: "That permanent loses the prepared designation at the time the
            // spell becomes cast".
            s.unprepare(source)?;
        }
        event::settle(s, t, sink, cast)?;
    } else {
        sink.push(ability_event(entry));
    }
    if t.listens_anywhere().hears(EventKind::Targeted) {
        targeted(s, t)?;
    }
    Ok(())
}

/// Matches the triggers of the objects the spell or ability on top of the stack targets, now
/// that its targets are chosen and it is cast, activated or put on the stack (see [CR 603.2e]):
/// "Some trigger events use the word 'becomes' ... These trigger only at the time the named
/// event happens". Each object once, however many of the targets it is. Asked only in a game
/// whose cards listen to such an event, so others pay one AND.
///
/// [CR 603.2e]: https://yawgatog.com/resources/magic-rules/#R6032e
#[cold]
#[inline(never)]
pub(crate) fn targeted<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    let entry = top(s);
    let controller = entry.controller();
    let spell = entry.spell();
    let objects: Bitboard<L::Slot> = (entry.targets.iter())
        .filter_map(|target| target.as_object())
        .filter(|&object| s.is_current(object))
        .map(|object| object.slot)
        .collect();
    for &slot in s.in_game_order(t, objects)?.iter() {
        let object = s.object_ref(slot);
        trigger::match_event(
            s,
            t,
            &Event::Targeted {
                object,
                controller,
                spell,
            },
        )?;
    }
    Ok(())
}

/// The number of other spells cast before the spell just cast this turn, by every player, which
/// a "when you cast" ability keeps as it triggers, for storm (see [CR 702.40a]): "copy it for each
/// other spell that was cast before it this turn." The spell itself was counted as it became
/// cast, before its Cast event. Zero in a game that keeps no count of spells cast.
///
/// [CR 702.40a]: https://yawgatog.com/resources/magic-rules/#R70240a
pub(crate) fn cast_before<L: Layout>(s: &State<L>) -> Result<L::Count, Full> {
    use beryl_kernel::Number as _;
    let mut total = 0_i64;
    for p in s.players().in_seat_order() {
        total += s.counted(Count::SpellsCast, p).to_i64();
    }
    L::Count::try_from_i64((total - 1).max(0)).ok_or(Full::here())
}

/// The [`Event::Ability`] that says `entry`, an ability on the stack. It goes straight to the
/// sink: no trigger listens to it and it changes nothing.
pub(super) fn ability_event<L: Layout>(entry: &StackEntry<L>) -> Event<L> {
    Event::Ability {
        entry: entry.clone(),
    }
}

/// The open question of the machine.
pub(crate) fn decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    c: &Casting<L>,
) -> Result<Decision<L>, Full> {
    let ask = |kind: DecisionKind, candidates: Candidates<L>, prompt: Prompt| Decision {
        player: c.player,
        decider: c.player,
        kind,
        candidates,
        prompt,
        about: Bitboard::EMPTY,
        filter: None,
    };
    let options = |kind, list, prompt| ask(kind, Candidates::Options(list), prompt);
    Ok(match c.step {
        CastStep::X => options(
            DecisionKind::X,
            super::x_options::x_options(s, t, c)?,
            Prompt::new(Purpose::X),
        ),
        CastStep::Phyrexian => phyrexian::decision(s, t, c)?,
        CastStep::Replicate { most } => replicate::decision(t, top(s), c.player, most)?,
        CastStep::Modes(picks) => super::modal::decision(s, t, c, picks)?,
        CastStep::TargetCount => {
            let entry = top(s);
            let spec = target_spec(s, t, entry, c.spec).expect("the pending target spec");
            // "Up to X" reads the X announced before the targets (see CR 601.2c).
            let most = spec.most(entry.x.to_u8_saturating());
            let candidates = u8::try_from(target_options(s, t, c).count(s)).unwrap_or(u8::MAX);
            let most = candidates.min(most);
            let mut list: L::Queue<Opt<L>, OPTIONS> = Default::default();
            for n in spec.minimum..=most {
                list.push(Opt::Number(L::Count::from(n)))?;
            }
            let count = Prompt::new(Purpose::Target)
                .most(u16::from(spec.most(entry.x.to_u8_saturating())))
                .part(Part::Count);
            options(DecisionKind::TargetCount, list, count)
        }
        // The targets of one spec are one prompt, which says how many are still to choose.
        // A spec that can choose players lists them as options, by seat, which a `Choice`
        // counts in, and then any objects it can also choose, in the candidate order. One
        // that chooses abilities on the stack lists them as options too.
        CastStep::Target { left } => ask(
            DecisionKind::Target,
            target_candidates(s, t, c)?,
            Prompt::new(Purpose::Target).most(u16::from(left)),
        ),
        CastStep::DivideDamage {
            place,
            remaining,
            most,
        } => return divide::decision(top(s), c.player, place, remaining, most),
        CastStep::Plan if super::outlets::offered(s, t, c.player) => {
            super::outlets::plan_decision(s, t, sink, c)?
        }
        CastStep::Plan => {
            let entry = top(s);
            let cost = total_cost(s, t, entry, c)?;
            let mut matched = cost;
            let plans = mana_payment::plans(s, t, sink, entry, &mut matched, false)?;
            let mut list: L::Queue<Opt<L>, OPTIONS> = Default::default();
            for i in 0..plans.len() {
                list.push(Opt::Plan(index::<L>(i)))?;
            }
            let plan = Prompt::new(Purpose::Mana)
                .cost(cost.map_generic(beryl_kernel::UnsignedNumber::to_u8_saturating))
                .part(Part::Plan);
            options(DecisionKind::PaymentPlan, list, plan)
        }
        CastStep::Manual { remaining } => mana_payment::manual_decision(s, t, c, remaining)?,
        CastStep::Objects(_) => parts::decision(s, t, c)?,
        CastStep::Outlet {
            slot,
            ability,
            paid,
            remaining,
        } => super::outlets::outlet_decision(s, t, c, slot, ability, paid, remaining)?,
    })
}

/// Applies an answer to the machine's question: an option, or an object for a target.
#[allow(clippy::too_many_lines)]
pub(crate) fn perform<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut c: Casting<L>,
    option: Option<Opt<L>>,
    object: Option<L::Slot>,
) -> Result<(), Full> {
    let num = |msg| match option {
        Some(Opt::Number(n)) => n.to_u8_saturating(),
        _ => unreachable!("{msg}"),
    };
    match c.step {
        CastStep::X => {
            let Some(Opt::Number(x)) = option else {
                unreachable!("an X answer");
            };
            s.announce_x(x);
            c.step = phyrexian::after_x(s, t, top(s), c.free());
            settle_optional_payment(s, t, &mut c)?;
        }
        CastStep::Phyrexian => {
            c.phyrexian_life = num("Phyrexian life");
            c.step = replicate::after_phyrexian(s, t, top(s));
            if matches!(c.step, CastStep::Replicate { .. }) {
                replicate::settle(s, t, &mut c)?;
            }
        }
        CastStep::Replicate { .. } => {
            c.replicates = num("replicates");
            c.step = super::modal::first(s, t, top(s));
        }
        CastStep::Modes(picks) => {
            let x = super::costs::announces_x(t, top(s), c.free());
            c.step = super::modal::answer(s, t, c.player, picks, option, x)?;
        }
        CastStep::TargetCount => {
            c.step = CastStep::Target {
                left: num("target count"),
            }
        }
        CastStep::Target { left } => {
            let target = match (option, object) {
                (Some(Opt::Player(player)), _) => Target::player(c.spec, player),
                (Some(Opt::Ability(place)), _) => {
                    let place = s.peel_stack_entry(place.into())?;
                    Target::ability(c.spec, place)
                }
                (Some(Opt::Object(slot)), _) | (_, Some(slot)) => {
                    let slot = crate::zones::tokens::stack::split_one(s, slot)?;
                    let slot = crate::objects::copy::peel_spell_copy(s, t, sink, slot)?;
                    Target::object(c.spec, s.object_ref(slot))
                }
                _ => unreachable!("a target"),
            };
            s.announce_target(target)?;
            c.step = CastStep::Target { left: left - 1 };
        }
        CastStep::DivideDamage {
            place, remaining, ..
        } => return divide::announce(s, t, sink, c, place, remaining, num("damage share")),
        CastStep::Plan if !matches!(option, Some(Opt::Plan(_))) => {
            let option = option.expect("an answer to a payment");
            return super::outlets::take(s, t, sink, c, option, false);
        }
        CastStep::Plan => {
            let Some(Opt::Plan(i)) = option else {
                unreachable!("a payment plan");
            };
            let entry = top(s);
            let mut matched = total_cost(s, t, entry, &c)?;
            let paying = mana::Paying::entry(s, t, entry);
            let exclude = spent_by_entry(t, entry);
            let plans = mana_payment::plans(s, t, sink, entry, &mut matched, false)?;
            let spent = mana::pay(
                s,
                t,
                sink,
                c.player,
                matched,
                exclude,
                plans.get(i.into()).expect("an offered plan"),
                paying,
            )?;
            spent::record(s, t, &c, spent)?;
            return after_mana(s, t, sink, c);
        }
        CastStep::Objects(_) => return parts::perform(s, t, sink, c, option, object),
        CastStep::Outlet {
            slot,
            ability,
            paid,
            remaining,
        } => {
            return super::outlets::perform_outlet(
                s, t, sink, c, slot, ability, paid, remaining, option, object,
            );
        }
        CastStep::Manual { remaining } => {
            return mana_payment::perform_manual(
                s,
                t,
                sink,
                c,
                remaining,
                option.expect("a manual payment"),
            );
        }
    }
    advance(s, t, sink, c)
}
