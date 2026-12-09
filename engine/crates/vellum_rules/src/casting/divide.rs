//! Announces damage shares after targets and before costs, for spells and abilities.
//!
//! Implements: none. Uses the parent module’s casting rules to announce damage shares.
//!
//! See [CR 601.2d]: "If the spell requires the player to divide or distribute
//! an effect (such as damage or counters) among one or more targets, the player announces the
//! division. Each of these targets must receive at least one of whatever is being divided."
//! Triggered abilities make the same announcement (see CR 603.3d).
//!
//! [CR 601.2d]: https://yawgatog.com/resources/magic-rules/#R6012d

use vellum_card::{Behavior, Effect, Prompt, Purpose, Recipients};

use crate::decision::{Decision, DecisionKind, Opt};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::replacement::event::Sink;
use crate::state::{CastStep, Casting, StackEntry, State, Target, TargetPlace, placed};
use crate::table::GameTable;

use super::steps::{advance, finish_announcing, top};

/// The next division needing a choice, searching target specs in announcement order.
#[cold]
#[inline(never)]
pub(super) fn first<L: Layout>(
    state: &State<L>,
    table: &GameTable,
    entry: &StackEntry<L>,
    start: usize,
) -> Option<CastStep<L>> {
    let ability = entry.ability_in(table)?;
    let targets = entry.targets.as_slice();
    placed(targets).skip(start).find_map(|(place, target)| {
        let index = place.index();
        let spec = target.spec();
        if index > 0 && targets[index - 1].spec() == spec {
            return None;
        }
        let (declaration, effect, local) = if let Some(modal) = ability.modes() {
            let picks = state.spell_modes(entry.spell()?.slot);
            let (mode, local) = modal.target(picks, spec)?;
            (&mode.targets[local.index()], mode.effect, local)
        } else {
            let Behavior::Data(effect) = ability.body() else {
                return None;
            };
            (&ability.targets()[spec.index()], effect, spec)
        };
        let divides = effect.any(&|instruction| {
            matches!(instruction, Effect::DealDamage {
                to: Recipients::Divided { spec: ix, .. }, ..
            } if *ix == local)
        });
        // The definition check requires the target spec's maximum to equal the damage total.
        divides
            .then(|| for_group(entry, place, declaration.count))
            .flatten()
    })
}

/// Records a share, then asks for the next one that is not forced (see CR 601.2d).
#[cold]
pub(super) fn announce<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut c: Casting<L>,
    place: TargetPlace,
    remaining: u8,
    share: u8,
) -> Result<(), Full> {
    s.announce_damage_share(place, share)?;
    let Some(step) = next(s, t, top(s), place, remaining - share) else {
        return finish_announcing(s, t, sink, c);
    };
    c.step = step;
    advance(s, t, sink, c)
}

/// The next share of this group, or the first share of a later group if this one is forced.
fn next<L: Layout>(
    state: &State<L>,
    table: &GameTable,
    entry: &StackEntry<L>,
    place: TargetPlace,
    remaining: u8,
) -> Option<CastStep<L>> {
    let spec = entry.targets.as_slice()[place.index()].spec();
    let mut later = placed(entry.targets.as_slice()).skip(place.index() + 1);
    let (next, target) = later.next()?;
    if target.spec() != spec {
        return first(state, table, entry, next.index());
    }
    for_group(entry, next, remaining).or_else(|| {
        let (next_group, _) = later.find(|(_, target)| target.spec() != spec)?;
        first(state, table, entry, next_group.index())
    })
}

fn for_group<L: Layout>(
    entry: &StackEntry<L>,
    place: TargetPlace,
    remaining: u8,
) -> Option<CastStep<L>> {
    let others = group(entry, place).len() - 1;
    let most = remaining - u8::try_from(others).expect("the number of targets fits in a byte");
    (others != 0 && most > 1).then_some(CastStep::DivideDamage {
        place,
        remaining,
        most,
    })
}

fn group<L: Layout>(entry: &StackEntry<L>, place: TargetPlace) -> &[Target<L>] {
    let targets = &entry.targets.as_slice()[place.index()..];
    let len = targets
        .iter()
        .take_while(|target| target.spec() == targets[0].spec())
        .count();
    &targets[..len]
}

#[cold]
pub(super) fn decision<L: Layout>(
    entry: &StackEntry<L>,
    player: Seat,
    place: TargetPlace,
    remaining: u8,
    most: u8,
) -> Result<Decision<L>, Full> {
    let mut options: L::Queue<_, { crate::decision::OPTIONS }> = Default::default();
    for share in 1..=most {
        options.push(Opt::Number(L::Count::from(share)))?;
    }
    let about = group(entry, place)
        .iter()
        .filter_map(|target| target.as_object())
        .map(|r| r.slot)
        .collect();
    let prompt = Prompt::new(Purpose::DivideDamage)
        .count(u16::from(remaining))
        .most(u16::from(remaining));
    Ok(Decision::options(player, DecisionKind::ChooseObject, options, prompt).about(about))
}
