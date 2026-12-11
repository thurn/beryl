//! Changing the targets of a spell or ability on the stack ([CR 115.7]): "Some effects allow a
//! player to change the target(s) of a spell or ability, and other effects allow a player to
//! choose new targets for a spell or ability."
//!
//! [`StackEffect::ChangeTargets`] names the spell or ability (a target of the resolving
//! ability) and how its targets change ([`TargetChange`]). The resolving ability's controller
//! makes every choice. Each target's candidates are those its spec can choose now, read for
//! the entry as it chose them ([`casting::changed_targets`]), and each new target becomes a
//! target, so "becomes the target" abilities trigger (see CR 603.2e).
//!
//! Implements: CR 115.7
//!
//! [CR 115.7]: https://yawgatog.com/resources/magic-rules/#R1157
//! [`StackEffect::ChangeTargets`]: vellum_card::StackEffect::ChangeTargets

use vellum_card::{Objects, TargetChange};

use crate::bitboard::Bitboard;
use crate::card::{Flow, Prompt, Purpose};
use crate::casting::{self, TargetSet};
use crate::decision::Opt;
use crate::interpret::Run;
use crate::layout::{Layout, Queue as _};
use crate::objects::copy::{choose_target, option_of};
use crate::replacement::event::EventKind;
use crate::state::{State, Target, TargetPlace, placed};

/// [`StackEffect::ChangeTargets`](vellum_card::StackEffect::ChangeTargets): changes the targets
/// of the spell or ability `of` names as `how` says. A spell or ability that has left the
/// stack, or whose targets can't change as `how` requires, is left as it is.
#[cold]
#[inline(never)]
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    of: Objects,
    how: TargetChange,
) -> Flow {
    run.carry_out_or_nothing(None)?;
    let Some(place) = entry_place(run, of) else {
        return Ok(());
    };
    let changed = match how {
        TargetChange::ChangeTheTarget => change_every_target(run, place)?,
        TargetChange::ChooseNew => choose_new_targets(run, place)?,
        TargetChange::ChangeOneTo(to) => {
            let to = run.scene().objects(to);
            change_one_to(run, place, to)?
        }
    };
    let Some((place, objects)) = changed else {
        return Ok(());
    };
    run.count_as_done();
    let game = run.game();
    // See CR 603.2e: "Some trigger events use the word 'becomes' ... These trigger only at
    // the time the named event happens". Each new target becomes a target now.
    if !objects.is_empty() && game.table.listens_anywhere().hears(EventKind::Targeted) {
        casting::targeted(game.state, game.table, place, objects)?;
    }
    Ok(())
}

/// A change made: the changed entry's place on the stack after it, and the objects that
/// became its targets. None when nothing changed.
type Changed<L> = Option<(usize, Bitboard<<L as Layout>::Slot>)>;

/// The place on the stack of the spell or ability `of` names, counted from the bottom: a
/// spell by its object, an activated or triggered ability by its place. None once it has
/// left the stack.
fn entry_place<L: Layout>(run: &Run<'_, '_, L>, of: Objects) -> Option<usize> {
    let scene = run.scene();
    let s = run.state();
    if let Some(slot) = scene.objects(of).min(|slot| slot) {
        return s.spell_stack_position(slot);
    }
    let abilities = scene.abilities(of);
    let place = usize::try_from(abilities.trailing_zeros()).ok()?;
    (abilities != 0 && place < s.stack().len()).then_some(place)
}

/// The options a target is changed among: nothing to choose when there are none.
fn is_empty<L: Layout>(set: &TargetSet<L>) -> bool {
    set.objects.is_empty() && set.players.is_empty() && set.abilities == 0
}

/// Notes `target`, a new target of the entry at `place`, among the objects that became
/// targets, and moves `place` up past an entry the choice peeled off a batch below it.
fn note<L: Layout>(
    s: &State<L>,
    target: Target<L>,
    depth: usize,
    place: &mut usize,
    objects: &mut Bitboard<L::Slot>,
) {
    if s.stack().len() > depth {
        let inserted = target
            .as_object()
            .and_then(|r| s.spell_stack_position(r.slot))
            .or_else(|| match target.as_ability() {
                Some(crate::state::AbilityTarget::At(at)) => Some(at),
                _ => None,
            });
        if inserted.is_some_and(|inserted| inserted <= *place) {
            *place += 1;
        }
    }
    if let Some(r) = target.as_object() {
        objects.insert(r.slot);
    }
}

/// "Change the target of [spell]" ([CR 115.7a]): "each target can be changed only to another
/// legal target. If a target can't be changed to another legal target, the original target
/// is unchanged, even if the original target is itself illegal by then. If all the targets
/// aren't changed to other legal targets, none of them are changed." Every target must
/// change, so the player is not offered to keep one.
///
/// [CR 115.7a]: https://yawgatog.com/resources/magic-rules/#R1157a
fn change_every_target<L: Layout>(
    run: &mut Run<'_, '_, L>,
    mut place: usize,
) -> Result<Changed<L>, crate::card::Stop> {
    let (game, _) = run.resolving();
    let count = game.state.stack()[place].targets.len();
    let all_can_change = count > 0
        && (0..count).all(|at| {
            casting::changed_targets(game.state, game.table, place, TargetPlace::new(at))
                .is_some_and(|set| !is_empty(&set))
        });
    if !all_can_change {
        return Ok(None);
    }
    let you = run.you();
    let prompt = Prompt::new(Purpose::ChangeTarget).most(1);
    let mut objects = Bitboard::EMPTY;
    for at in (0..count).map(TargetPlace::new) {
        let (game, resolution) = run.resolving();
        let Some(others) = casting::changed_targets(game.state, game.table, place, at) else {
            continue;
        };
        if is_empty(&others) {
            continue;
        }
        let target = game.state.stack()[place].targets.as_slice()[at.index()];
        let depth = game.state.stack().len();
        let new = choose_target(game, resolution, you, target, None, others, prompt, &mut [])?;
        note(game.state, new, depth, &mut place, &mut objects);
        game.state.set_stack_target(place, at, new);
    }
    Ok(Some((place, objects)))
}

/// "You may choose new targets for [spell]" ([CR 115.7d]): "the player may leave any number of
/// the targets unchanged, even if those targets would be illegal. If the player chooses to
/// change some or all of the targets, the new targets must be legal". Each target in the
/// order chosen, kept with the first option or changed to another.
///
/// [CR 115.7d]: https://yawgatog.com/resources/magic-rules/#R1157d
fn choose_new_targets<L: Layout>(
    run: &mut Run<'_, '_, L>,
    mut place: usize,
) -> Result<Changed<L>, crate::card::Stop> {
    let you = run.you();
    let prompt = Prompt::new(Purpose::Retarget).most(1);
    let count = run.state().stack()[place].targets.len();
    let mut objects = Bitboard::EMPTY;
    let mut changed = false;
    for at in (0..count).map(TargetPlace::new) {
        let (game, resolution) = run.resolving();
        let Some(others) = casting::changed_targets(game.state, game.table, place, at) else {
            continue;
        };
        if is_empty(&others) {
            continue;
        }
        let target = game.state.stack()[place].targets.as_slice()[at.index()];
        let kept = Some(option_of(target));
        let depth = game.state.stack().len();
        let new = choose_target(game, resolution, you, target, kept, others, prompt, &mut [])?;
        if new != target {
            changed = true;
            note(game.state, new, depth, &mut place, &mut objects);
            game.state.set_stack_target(place, at, new);
        }
    }
    Ok(changed.then_some((place, objects)))
}

/// "Change a target of [spell] to [object]" ([CR 115.7b]): "the process described in rule
/// 115.7a is followed, except that only one of those targets may be changed". Only a target
/// that `to` is a legal new target for can change. Where several can, the player picks which
/// one.
///
/// [CR 115.7b]: https://yawgatog.com/resources/magic-rules/#R1157b
fn change_one_to<L: Layout>(
    run: &mut Run<'_, '_, L>,
    place: usize,
    to: Bitboard<L::Slot>,
) -> Result<Changed<L>, crate::card::Stop> {
    let Some(slot) = to.min(|slot| slot) else {
        return Ok(None);
    };
    let you = run.you();
    let (game, resolution) = run.resolving();
    let entry = &game.state.stack()[place];
    let mut may_change: L::Queue<TargetPlace, 8> = Default::default();
    let mut current = TargetSet {
        objects: Bitboard::EMPTY,
        players: crate::PlayerSet::NOBODY,
        abilities: 0,
    };
    for (at, target) in placed(entry.targets.as_slice()) {
        let can = casting::changed_targets(game.state, game.table, place, at)
            .is_some_and(|set| set.objects.contains(slot));
        if can {
            may_change.push(at)?;
            current_insert(&mut current, target);
        }
    }
    let at = match may_change.len() {
        0 => return Ok(None),
        1 => may_change.as_slice()[0],
        _ => {
            let prompt = Prompt::new(Purpose::ChangeTarget).most(1);
            let picked =
                crate::interpret::choices::retarget(game, resolution, you, None, current, prompt)?;
            let targets = game.state.stack()[place].targets.as_slice();
            *may_change
                .as_slice()
                .iter()
                .find(|at| option_of(targets[at.index()]) == picked)
                .expect("the target picked")
        }
    };
    let target = game.state.stack()[place].targets.as_slice()[at.index()];
    let new = Target::object(target.spec(), game.state.object_ref(slot));
    game.state.set_stack_target(place, at, new);
    Ok(Some((place, Bitboard::single(slot))))
}

/// Adds `target` to `set`, as the option that names it.
fn current_insert<L: Layout>(set: &mut TargetSet<L>, target: Target<L>) {
    let option = option_of(target);
    if let Opt::Object(slot) = option {
        set.objects.insert(slot);
    } else if let Opt::Player(player) = option {
        set.players.insert(player);
    } else if let Opt::Ability(place) = option {
        let place: usize = place.into();
        if place < 64 {
            set.abilities |= 1 << place;
        }
    }
}
