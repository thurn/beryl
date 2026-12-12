//! Copying a spell ([CR 707.10]): "To copy a spell, activated ability, or triggered ability
//! means to put a copy of it onto the stack; a copy of a spell isn't cast and a copy of an
//! activated ability isn't activated."
//!
//! A copy of a spell is an object in a slot of the shared pool, which holds tokens and spell
//! copies, marked as a token: a copy of a permanent spell becomes a token as it resolves
//! (see [CR 608.3f]). A prepare spell uses the same pool representation, and is cast under
//! its own permission (see CR 723.3c). A copy made by this module takes the original's
//! copiable values with the copier's exception, and a stack entry with the original's face,
//! targets, X and casting options paid. No "when you cast" ability triggers and no count
//! of spells cast counts it. When it leaves the stack it goes where a spell's card would, and
//! the state-based check ends it there (see [CR 704.5e]): "If a copy of a spell is in a zone other
//! than the stack, it ceases to exist."
//!
//! [CR 707.10]: https://yawgatog.com/resources/magic-rules/#R70710
//! [CR 608.3f]: https://yawgatog.com/resources/magic-rules/#R6083f
//! [CR 704.5e]: https://yawgatog.com/resources/magic-rules/#R7045e
//!
//! Implements: CR 700.2f, CR 700.2g, CR 707.10

use vellum_card::{Amount, ExceptIx, ModePicks, Objects, Words};
use vellum_kernel::memos::Memo;
use vellum_kernel::stacks::TriggerBatch as _;
use vellum_kernel::{Number as _, UnsignedNumber as _};

use crate::additions::Addition;
use crate::bitboard::Bitboard;
use crate::card::{Prompt, Purpose, Stop};
use crate::casting;
use crate::decision::Opt;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::ids::SlotId;
use crate::interpret::choices;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::query::Copiable;
use crate::replacement::event::{self, Event, EventKind, Reason, Sink};
use crate::resolution::Resolution;
use crate::state::{
    AbilityTarget, DamageShares, ObjectRef, StackEntry, StackItem, State, Target, TargetPlace, Zone,
};
use crate::table::Capability;
use crate::table::GameTable;

/// Maximum number of individual retarget prompts offered during a large batched `CopySpell`
/// before remaining copies keep the original targets in one batched stack entry, preventing
/// `decisions_per_turn` overflow on huge Storm counts.
const TARGETED_BATCH_CAP: u64 = 64;

/// [`Effect::CopySpell`](vellum_card::Effect::CopySpell): "Copy [spells] [count] times[, except
/// ...]. You may choose new targets for the copies" (CR 707.10). Each spell still on the stack
/// is copied `count` times, the spells in the order their entries are on the stack, from the
/// bottom. The ability's own spell that has left the stack, as a storm trigger's countered
/// spell has, is copied as it last existed there ([`State::departed_spell`]), since the
/// ability exists independently of it (see [CR 113.7a]) and uses its last known information
/// (see [CR 608.2h]): "if it's no longer in that zone ... the effect uses the object's last known
/// information." The ability's controller controls and owns the copies ([CR 707.10]): "A copy
/// of a spell is owned by the player under whose control it was put on the stack." The
/// outcome is the copies.
///
/// [`State::departed_spell`]: crate::state::State::departed_spell
/// [CR 113.7a]: https://yawgatog.com/resources/magic-rules/#R1137a
/// [CR 608.2h]: https://yawgatog.com/resources/magic-rules/#R6082h
/// [CR 707.10]: https://yawgatog.com/resources/magic-rules/#R70710
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    spells: Objects,
    count: Amount,
    except: Option<ExceptIx>,
    new_targets: bool,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().amount(count)?;
    let chosen = run.scene().objects(spells);
    let entry = &run.resolution().entry;
    let controller = entry.controller();
    // See CR 707.9b: the exception is one the ability's own face lists, and the copy takes it
    // after those of what it copies. Its color words read through the text changes of the
    // spell or ability making the copy (see CR 612.1), as they are now.
    let addition = except.map(|ix| Addition::new(entry.card(), entry.face(), ix));
    let words = run.state().entry_words(entry);
    let departed = match spells {
        Objects::This => (entry.source())
            .filter(|&source| run.state().spell(source).is_none())
            .and_then(|source| run.state().departed_spell(source))
            .cloned(),
        Objects::Target(_)
        | Objects::AttachedTo
        | Objects::Those
        | Objects::Each
        | Objects::LastOfThose
        | Objects::TriggeredOn
        | Objects::TriggeredOnIn(_)
        | Objects::ExiledWithThis
        | Objects::Pair
        | Objects::LibraryTop { .. }
        | Objects::Matching(..)
        | Objects::ExceptThose(_)
        | Objects::PutOntoBattlefieldWithThis
        | Objects::Convoked
        | Objects::DrawnThisTurn(_)
        | Objects::Carried
        | Objects::CarriedYouControl
        | Objects::All { .. }
        | Objects::InZoneOf { .. }
        | Objects::CardsIn { .. }
        | Objects::Everywhere(_)
        | Objects::Paid(_)
        | Objects::Other(_) => None,
    };
    let copies = Copies {
        count,
        controller,
        addition,
        words,
        new_targets,
    };
    let mut made = Bitboard::EMPTY;
    let divides = run
        .game()
        .table
        .can(crate::table::Capability::DividesDamage);
    // The copies go on above the entries there now, whose places stay as they are.
    for place in 0..run.state().stack().len() {
        let original = run.state().stack()[place].clone();
        let Some(slot) = (original.spell())
            .map(|spell| spell.slot)
            .filter(|&slot| chosen.contains(slot))
        else {
            continue;
        };
        let what = run.state().copiable(slot);
        let modes = if run.game().table.can(crate::table::Capability::ModalSpells) {
            run.state().spell_modes(slot)
        } else {
            ModePicks::default()
        };
        let shares = if divides {
            run.state().stack_damage_shares(place)
        } else {
            DamageShares::default()
        };
        copies.make(run, &original, what, modes, &shares, &mut made)?;
    }
    if let Some(row) = departed {
        copies.make(
            run,
            &row.entry,
            row.copiable,
            row.modes,
            &row.damage_shares,
            &mut made,
        )?;
    }
    Ok(Outcome::acted_on(run.state(), made))
}

/// How an [`instruction`] makes the copies of each spell it copies.
struct Copies<L: Layout> {
    count: L::Count,
    controller: Seat,
    addition: Option<Addition<L::Card>>,
    /// The text changes of the spell or ability making the copies, which the exception's
    /// words read through.
    words: Words,
    new_targets: bool,
}

impl<L: Layout> Copies<L> {
    /// Puts `count` copies of the spell whose entry is `original` and whose copiable values
    /// are `what` on the stack, noting each in `made`.
    fn make(
        &self,
        run: &mut Run<'_, '_, L>,
        original: &StackEntry<L>,
        mut what: Copiable<L>,
        modes: ModePicks,
        shares: &DamageShares<L>,
        made: &mut Bitboard<L::Slot>,
    ) -> Result<(), Stop> {
        let total = self.count.to_u64();
        if total == 0 {
            return Ok(());
        }
        if let Some(addition) = self.addition {
            what = what.with_addition_read(addition, run.game().table, &self.words)?;
        }
        if !L::Batch::SUPPORTED || total == 1 || !run.game().table.batches() {
            for _ in 0..total {
                let (game, resolution) = run.resolving();
                let mut copy = original.clone();
                if self.new_targets {
                    choose_new_targets(game, resolution, self.controller, &mut copy, modes, what)?;
                }
                made.insert(put_copy(
                    game,
                    original.spell(),
                    self.controller,
                    what,
                    copy,
                    modes,
                    shares.clone(),
                    1,
                )?);
            }
            return Ok(());
        }
        if !self.new_targets || original.targets.is_empty() {
            let (game, _) = run.resolving();
            made.insert(put_copy(
                game,
                original.spell(),
                self.controller,
                what,
                original.clone(),
                modes,
                shares.clone(),
                total,
            )?);
            return Ok(());
        }
        if total <= TARGETED_BATCH_CAP {
            return self.make_targeted_small(run, original, what, modes, shares, made, total);
        }
        self.make_targeted_large(run, original, what, modes, shares, made, total)
    }

    /// Creates `total <= TARGETED_BATCH_CAP` targeted copies in `Large`, asking for each copy's
    /// targets individually while coalescing consecutive identical-target copies into one batch.
    #[allow(
        clippy::too_many_arguments,
        reason = "mirrors Copies::make parameters for the small-count targeted loop"
    )]
    fn make_targeted_small(
        &self,
        run: &mut Run<'_, '_, L>,
        original: &StackEntry<L>,
        what: Copiable<L>,
        modes: ModePicks,
        shares: &DamageShares<L>,
        made: &mut Bitboard<L::Slot>,
        total: u64,
    ) -> Result<(), Stop> {
        let mut last_slot: Option<L::Slot> = None;
        for _ in 0..total {
            let (game, resolution) = run.resolving();
            let mut copy = original.clone();
            choose_new_targets(game, resolution, self.controller, &mut copy, modes, what)?;
            if let Some(prev_slot) = last_slot
                && let Some(top) = game.state.stack().last()
                && top.spell().is_some_and(|r| r.slot == prev_slot)
                && top.targets.as_slice() == copy.targets.as_slice()
            {
                let next = top.batch.count().saturating_add(1);
                game.state.set_top_batch_count(next);
                // The copy joins the entry before it, but it was put on the stack all the same.
                if game.table.listens_anywhere().hears(EventKind::SpellCopied) {
                    copied(game.state, game.table, prev_slot, self.controller, 1)?;
                }
            } else {
                let slot = put_copy(
                    game,
                    original.spell(),
                    self.controller,
                    what,
                    copy,
                    modes,
                    shares.clone(),
                    1,
                )?;
                made.insert(slot);
                last_slot = Some(slot);
            }
        }
        Ok(())
    }

    /// Creates `total > TARGETED_BATCH_CAP` targeted copies in `Large`, peeling 1 copy each time
    /// the player chooses a new target (up to `TARGETED_BATCH_CAP`) and batching all remaining
    /// copies with the original targets into 1 stack entry.
    #[allow(
        clippy::too_many_arguments,
        reason = "mirrors Copies::make parameters for the large-count targeted loop"
    )]
    fn make_targeted_large(
        &self,
        run: &mut Run<'_, '_, L>,
        original: &StackEntry<L>,
        what: Copiable<L>,
        modes: ModePicks,
        shares: &DamageShares<L>,
        made: &mut Bitboard<L::Slot>,
        total: u64,
    ) -> Result<(), Stop> {
        let mut remaining = total;
        let mut peels: u64 = 0;
        while remaining > 0 {
            let (game, resolution) = run.resolving();
            let mut copy = original.clone();
            choose_new_targets(game, resolution, self.controller, &mut copy, modes, what)?;
            if copy.targets.as_slice() == original.targets.as_slice() {
                made.insert(put_copy(
                    game,
                    original.spell(),
                    self.controller,
                    what,
                    copy,
                    modes,
                    shares.clone(),
                    remaining,
                )?);
                break;
            }
            made.insert(put_copy(
                game,
                original.spell(),
                self.controller,
                what,
                copy,
                modes,
                shares.clone(),
                1,
            )?);
            remaining -= 1;
            peels += 1;
            if remaining > 0 && peels >= TARGETED_BATCH_CAP {
                let (game, _) = run.resolving();
                made.insert(put_copy(
                    game,
                    original.spell(),
                    self.controller,
                    what,
                    original.clone(),
                    modes,
                    shares.clone(),
                    remaining,
                )?);
                break;
            }
        }
        Ok(())
    }
}

/// Asks `controller` for each target of `copy` in the order they were chosen whether to keep it
/// or choose a new one, and sets each as it is answered
/// ([CR 707.10c](https://yawgatog.com/resources/magic-rules/#R70710c)): "The player may leave
/// any number of the targets unchanged, even if those targets would be illegal. If the player
/// chooses to change some or all of the targets, the new targets must be legal."
fn choose_new_targets<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    controller: Seat,
    copy: &mut StackEntry<L>,
    modes: ModePicks,
    what: Copiable<L>,
) -> Result<(), Stop> {
    copy.item = StackItem::Spell {
        object: ObjectRef::default(),
        controller,
        card: copy.card(),
        face: copy.face(),
        costs: copy.costs(),
    };
    let Some(ability) = copy.ability_in(game.table) else {
        return Ok(());
    };
    let colors = game
        .table
        .can(Capability::Hexproof)
        .then(|| what.colors(game.table));
    for i in 0..copy.targets.len() {
        let place = TargetPlace::new(i);
        let target = copy.targets.as_slice()[i];
        let spec = target.spec();
        let declaration = if let Some(modal) = ability.modes() {
            let (mode, local) = modal.target(modes, spec).expect("a chosen mode's target");
            &mode.targets[local.index()]
        } else if let Some(declaration) = ability.targets().get(spec.index()) {
            declaration
        } else {
            // A target of a card spliced onto the original keeps its target: the copy has no
            // object yet to read the spliced cards from.
            continue;
        };
        let others = casting::new_targets(
            game.state,
            game.table,
            copy,
            declaration,
            place,
            casting::Itself::copy(colors),
        );
        let kept = Some(option_of(target));
        let prompt = Prompt::new(Purpose::Retarget).most(1);
        let (earlier, _) = copy.targets.as_mut_slice().split_at_mut(i);
        let chosen = choose_target(
            game, resolution, controller, target, kept, others, prompt, earlier,
        )?;
        copy.targets.as_mut_slice()[i] = chosen;
    }
    Ok(())
}

/// Asks `controller` for a new target in place of `target`, one of `others` or, where it may
/// be kept, `kept`, the option that names it, with `prompt`, and returns the target chosen:
/// the step of a copy's "choose new targets" (see CR 707.10c) and of an effect that changes
/// the targets of a spell or ability on the stack (see CR 115.7). A batched ability or spell
/// copy chosen in the large layout is first peeled into an entry of its own, and the ability
/// places of `earlier`, targets chosen before it, are moved up past that entry.
#[allow(clippy::too_many_arguments)]
pub(crate) fn choose_target<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    controller: Seat,
    target: Target<L>,
    kept: Option<Opt<L>>,
    others: casting::TargetSet<L>,
    prompt: Prompt,
    earlier: &mut [Target<L>],
) -> Result<Target<L>, Stop> {
    let spec = target.spec();
    let chosen = choices::retarget(game, resolution, controller, kept, others, prompt)?;
    Ok(match chosen {
        Opt::Player(player) => Target::player(spec, player),
        Opt::Ability(place) => {
            let raw: usize = place.into();
            let peeled = game.state.peel_stack_entry(raw)?;
            if peeled != raw {
                for prev in earlier.iter_mut() {
                    if let Some(AbilityTarget::At(p)) = prev.as_ability()
                        && p >= peeled
                    {
                        *prev = Target::ability(prev.spec(), p + 1);
                    }
                }
            }
            Target::ability(spec, peeled)
        }
        Opt::Object(slot) if Some(chosen) != kept => {
            let slot = crate::zones::tokens::stack::split_one(game.state, slot)?;
            let slot = peel_spell_copy(game.state, game.table, game.sink, slot)?;
            Target::object(spec, game.state.object_ref(slot))
        }
        Opt::Object(_)
        | Opt::Pass
        | Opt::PlayLand(_)
        | Opt::Play
        | Opt::Draw
        | Opt::Keep
        | Opt::Mulligan
        | Opt::ConvokeHybrid { .. }
        | Opt::FreeMulligan
        | Opt::Trigger(_)
        | Opt::Yes
        | Opt::No
        | Opt::Done
        | Opt::Attack { .. }
        | Opt::AttackAll(_)
        | Opt::Defender(_)
        | Opt::AttackPlayer(_)
        | Opt::Block(_)
        | Opt::Lethal(_)
        | Opt::Cast { .. }
        | Opt::Activate { .. }
        | Opt::Mana { .. }
        | Opt::Pool(_)
        | Opt::Number(_)
        | Opt::Plan(_)
        | Opt::TurnFaceUp(_)
        | Opt::Companion => target,
    })
}

/// A target as the option that names it.
pub(crate) fn option_of<L: Layout>(target: Target<L>) -> Opt<L> {
    if let Some(r) = target.as_object() {
        return Opt::Object(r.slot);
    }
    if let Some(player) = target.as_player() {
        return Opt::Player(player);
    }
    match target.as_ability() {
        Some(AbilityTarget::At(place)) => Opt::Ability(crate::layout::index::<L>(place)),
        // An ability that has left the stack: an option no other target is.
        _ => Opt::Done,
    }
}

/// Peels 1 copy off a batched spell copy on the stack (`batch.count() > 1`) into a fresh pool
/// slot immediately above it, leaving `count - 1` copies batched. Returns the peeled slot, or
/// `slot` unchanged when it is not a batched spell copy.
pub(crate) fn peel_spell_copy<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    slot: L::Slot,
) -> Result<L::Slot, Full> {
    if !L::Batch::SUPPORTED || s.object(slot).zone() != Zone::Stack {
        return Ok(slot);
    }
    let Some(place) = s.spell_stack_position(slot) else {
        return Ok(slot);
    };
    if s.stack()[place].batch.count() <= 1 {
        return Ok(slot);
    }
    let controller = s.stack()[place].controller();
    let what = s.copiable(slot);
    let modes = if t.can(crate::table::Capability::ModalSpells) {
        s.spell_modes(slot)
    } else {
        ModePicks::default()
    };
    let shares = if t.can(crate::table::Capability::DividesDamage) {
        s.stack_damage_shares(place)
    } else {
        DamageShares::default()
    };
    let new_slot = L::Slot::pool()
        .find(|&candidate| s.object(candidate).zone() == Zone::Nowhere)
        .ok_or(Full::here())?;
    let face = s.make_token(t, new_slot, controller, what)?;
    event::move_one(s, t, sink, new_slot, Zone::Stack, Reason::Effect)?;
    let spell = s
        .spell(s.object_ref(new_slot))
        .expect("a peeled spell copy just put on the stack");
    s.become_spell(spell, face, controller);
    if !modes.is_empty() {
        s.remember(new_slot, Memo::Modes(modes))?;
    }
    let kicked = casting::times_kicked(s, t, slot);
    if !kicked.is_zero() {
        s.remember(new_slot, Memo::Kicked(kicked))?;
    }
    if casting::splice::has_spliced(s, t, slot) {
        casting::splice::copy(s, slot, new_slot)?;
    }
    casting::gift::copy(s, t, slot, new_slot)?;
    let new_ref = s.object_ref(new_slot);
    s.peel_spell_stack_entry(place, new_ref, shares)?;
    Ok(new_slot)
}

/// Puts a copy (or a batch of `batch_count` identical copies in `Large`) with the copiable values
/// `what` and the entry `copy` (the original's, its targets chosen) on the stack under
/// `controller`'s control, in a free slot of the shared pool. Returns its slot. [`Full`] if the
/// pool or the stack has no room: the game then moves to the large layout, which has more of both.
/// `from` is the spell copied, whose choices made as it was cast (the times it was kicked, the
/// cards spliced onto it, the opponent promised its gift) the copy keeps. It is passed apart
/// from `copy`, whose object choosing new targets has already cleared.
#[allow(clippy::too_many_arguments)]
fn put_copy<L: Layout>(
    game: &mut Game<'_, L>,
    from: Option<ObjectRef<L>>,
    controller: Seat,
    what: Copiable<L>,
    mut copy: StackEntry<L>,
    modes: ModePicks,
    shares: DamageShares<L>,
    batch_count: u64,
) -> Result<L::Slot, Full> {
    let (s, t) = (&mut *game.state, game.table);
    let original = from.filter(|&original| s.is_current(original));
    let kicked = original.map_or(L::Count::ZERO, |original| {
        casting::times_kicked(s, t, original.slot)
    });
    let slot = L::Slot::pool()
        .find(|&slot| s.object(slot).zone() == Zone::Nowhere)
        .ok_or(Full::here())?;
    let face = s.make_token(t, slot, controller, what)?;
    // It is put on the stack, not cast (CR 707.10): no Cast event follows.
    event::move_one(s, t, game.sink, slot, Zone::Stack, Reason::Effect)?;
    let spell = s
        .spell(s.object_ref(slot))
        .expect("a spell copy just put on the stack");
    s.become_spell(spell, face, controller);
    let (card, _) = s.definition(slot).record(t);
    copy.item = StackItem::Spell {
        object: s.object_ref(slot),
        controller,
        card,
        face,
        costs: copy.costs(),
    };
    if L::Batch::SUPPORTED {
        copy.batch = L::Batch::of(batch_count, false).expect("spell copy batch count >= 1");
    }
    // CR 700.2f: "Changing a spell or ability’s target can’t change its mode."
    // CR 700.2g: "A copy of a modal spell or ability copies the mode(s) chosen for it."
    if !modes.is_empty() {
        s.remember(slot, Memo::Modes(modes))?;
    }
    // The number of times the spell was kicked is a choice made for it (see CR 707.10).
    if !kicked.is_zero() {
        s.remember(slot, Memo::Kicked(kicked))?;
    }
    // So are the cards spliced onto it.
    if let Some(original) = original
        && casting::splice::has_spliced(s, t, original.slot)
    {
        casting::splice::copy(s, original.slot, slot)?;
    }
    // And the opponent promised its gift.
    if let Some(original) = original {
        casting::gift::copy(s, t, original.slot, slot)?;
    }
    s.put_on_stack(game.sink, copy)?;
    // CR 707.10: "A copy of a spell or ability copies both the characteristics of the spell
    // or ability and all decisions made for it, including modes, targets, the value of X,
    // and additional or alternative costs."
    s.keep_stack_damage(shares)?;
    // See CR 707.10c: "the copy is put onto the stack with those targets."
    if t.listens_anywhere().hears(EventKind::Targeted) {
        casting::top_targeted(s, t)?;
    }
    if t.listens_anywhere().hears(EventKind::SpellCopied) {
        copied(s, t, slot, controller, batch_count)?;
    }
    Ok(slot)
}

/// Raises [`Event::SpellCopied`] for the copy in `slot` that `controller` just put on the
/// stack, once for each of the `count` copies it stands for in `Large`, for the abilities that
/// trigger on a spell copied ("whenever you cast or copy"). Out of line: only a game with such
/// an ability asks.
#[cold]
#[inline(never)]
fn copied<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    slot: L::Slot,
    controller: Seat,
    count: u64,
) -> Result<(), Full> {
    let copy = s.object_ref(slot);
    for _ in 0..count.max(1) {
        crate::stack::trigger::match_event(s, t, &Event::SpellCopied { copy, controller })?;
    }
    Ok(())
}
