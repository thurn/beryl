//! Replacement effects ([CR 614.1]): "Such effects watch for a particular event that would
//! happen and completely or partially replace that event with a different event."
//!
//! Each replaceable happening is decided here before the state changes: where an object that
//! is about to move goes and how a permanent enters ([`moving`]), and what happens instead of a
//! card drawn ([`draw`]). The caller then performs what is decided, so the
//! event that was replaced never happens and nothing triggers on it ([CR 614.6]): "If an event
//! is replaced, it never happens. A modified event occurs instead, which may in turn trigger
//! abilities." A creature exiled instead of being put into a graveyard did not die.
//!
//! The replacements come from three places: an entry of the Effects store on the object
//! ([`MoveReplacement`]), a static ability of a permanent ([`Replaced`]), and the entering
//! object's own abilities. The card table holds only replacements this module has code for
//! ([`vellum_kernel::replacement::check`]).
//!
//! Implements: CR 614.1, CR 614.5, CR 614.6, CR 616.1
//!
//! [CR 614.1]: https://yawgatog.com/resources/magic-rules/#R6141
//! [CR 614.6]: https://yawgatog.com/resources/magic-rules/#R6146

use crate::card::{
    Ability, AbilityKind, Drawers, ObjectAbility, Prompt, Purpose, Replaced, Replacement, Rewrite,
};
use crate::decision::{Choice, Decision, DecisionKind, OPTIONS, Opt};
use crate::filter::Evaluate;
use crate::fixed::{Fixed, Full};
use crate::interpret;
use crate::layout::{Layout, Queue};
use crate::profile::Stops;
use crate::replacement::event::{Entry, ReplacementKind, Sink};
use crate::state::{Count, CounterKind, MoveReplacement, StackEntry, State, TurnStep, Zone};
use crate::table::{Capability, GameTable};
use vellum_kernel::Number as _;
use vellum_kernel::reference::Spell;

mod counters;
mod damage;
mod destruction;
mod tokens;
pub(crate) use counters::{Counters, Entering, counters, entering_counters};
pub(crate) use damage::{Damage, damage};
pub(crate) use destruction::destruction;
pub(crate) use tokens::{Tokens, tokens};

pub(crate) mod devour;
mod draws;
mod enchant;
mod entering;
pub mod event;
mod paid_entry;
pub(crate) mod protection;
pub(crate) mod turns;

pub(crate) use devour::devouring;
pub use draws::dredges;
pub(crate) use draws::{DrawReplacement, draw, draw_count, dredge};
pub(crate) use enchant::{Enchants, enchants, may_enter_enchanting};
pub use entering::life_to_enter;
pub(crate) use entering::{
    chosen_to_enter, controls_at_least, entering_player, few_other_lands, pay_life_to_enter,
};
use entering::{entering, entering_copy, entering_destinations, entering_values, selected_copy};
pub use paid_entry::entering_cost;
pub(crate) use paid_entry::{
    cost_to_enter, enough as enough_to_enter, pay as pay_to_enter, payable_with, paying_to_enter,
    pick as pick_to_enter, whether as whether_to_enter,
};

/// A move proposed for one object of a batch, before the state changes: the proposal the
/// replacement effects of a move rewrite ([`moving`]). Where in a library it goes and why it
/// moves are the same for the whole batch, and are kept by the batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Move<L: Layout> {
    pub slot: L::Slot,
    pub from: Zone,
    pub to: Zone,
    /// How it enters, if it is put onto the battlefield.
    pub entry: Entry<L>,
    /// It moves as its spell resolves: a permanent spell becoming a permanent
    /// (see [CR 608.3a]): "If the object that's resolving has no targets, it becomes a permanent
    /// and enters the battlefield". Only that resolution moves objects for
    /// [`crate::replacement::event::Reason::Resolve`], so a card put onto the battlefield by an effect
    /// "wasn't cast", whichever zone it left. It is not in [`Entry`], which a batch of moves
    /// holds 128 of.
    ///
    /// [CR 608.3a]: https://yawgatog.com/resources/magic-rules/#R6083a
    pub cast: bool,
}

/// Applies the replacement effects of a move to `proposal`. If any effect could redirect
/// the move, [`moving_with_replacements`] checks it against the chosen copy before deciding
/// where the object goes. A permanent that still enters gets its own remaining entry
/// replacements ([`entering`]). The answers are read through `sink` so a paused move can
/// reach the same choices on replay.
#[inline]
pub(crate) fn moving<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut proposal: Move<L>,
) -> Result<Move<L>, Full> {
    let statics = s
        .replacing()
        .is_some_and(|r| r.replaces(ReplacementKind::Move));
    if statics
        || s.move_replacements(s.object_ref(proposal.slot))
            .next()
            .is_some()
        || crate::zones::command::replaces(s, proposal.slot, proposal.to)
    {
        return moving_with_replacements(s, t, sink, proposal, statics);
    }
    if proposal.to == Zone::Battlefield {
        let copied = entering_copy(s, t, sink, &proposal)?;
        proposal.entry = entering(s, t, sink, proposal.slot, proposal.entry, copied)?;
    }
    Ok(proposal)
}

/// A replacement effect that applies to a move, by where it comes from: what [CR 614.5] counts
/// as having applied. "A replacement effect doesn't invoke itself repeatedly; it gets only one
/// opportunity to affect an event or any modified events that may replace that event."
///
/// [CR 614.5]: https://yawgatog.com/resources/magic-rules/#R6145
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source<S> {
    /// An entry of the Effects store on the moving object.
    Effect(MoveReplacement),
    /// A static ability of a permanent, which may be one of a card under it.
    Ability(S, ObjectAbility),
    /// The rule that lets a commander's owner put it into the command zone instead of a hand
    /// or library (see CR 903.9b), which may apply to the same event more than once.
    Commander,
}

/// The new destination and the counter the move itself puts on the object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Destination {
    zone: Zone,
    counter: Option<CounterKind>,
}

impl From<Zone> for Destination {
    fn from(zone: Zone) -> Self {
        Self {
            zone,
            counter: None,
        }
    }
}

/// The most replacements one move can meet: [`moving_with_replacements`] holds this many.
const MOST: usize = 16;

type Destinations<S> = Fixed<Option<(Source<S>, Destination)>, MOST>;

/// Applies the replacements that can redirect the move while the layer results are current.
///
/// Applying them follows [CR 616.1]: "If two or more replacement and/or prevention effects are
/// attempting to modify the way an event affects an object or player, the affected object's
/// controller (or its owner if it has no controller) or the affected player chooses one to
/// apply". The effects that apply and have not applied are collected, one is applied, and
/// they are collected again ([CR 616.1f]): "Once the chosen effect has been applied, this
/// process is repeated (taking into account only replacement or prevention effects that would
/// now be applicable) until there are no more left to apply."
///
/// Effects with the same destination and counter are one candidate, applied together:
/// which of two Rest in Peace exiles a card makes no difference. A self-replacement effect
/// ([CR 616.1a]), such as "counter it; if it is countered this way, exile it instead", was
/// applied by the instruction that asked for the move, before it got here. An entry copy is
/// chosen before the first collection for a move to the battlefield ([CR 616.1c]): "If any
/// of the replacement and/or prevention effects would cause an object to become a copy of
/// another object as it enters the battlefield, one of them must be chosen." No replacement
/// changes control or turns a face (CR 616.1b and 616.1d). Apply the remaining candidates
/// under [CR 616.1e]: "Any of the applicable replacement and/or prevention effects may be chosen."
/// Where two candidates differ, the affected player chooses which applies first.
///
/// [`Full`] past [`MOST`] replacements.
///
/// [CR 616.1]: https://yawgatog.com/resources/magic-rules/#R6161
/// [CR 616.1f]: https://yawgatog.com/resources/magic-rules/#R6161f
/// [CR 616.1a]: https://yawgatog.com/resources/magic-rules/#R6161a
/// [CR 616.1c]: https://yawgatog.com/resources/magic-rules/#R6161c
/// [CR 616.1e]: https://yawgatog.com/resources/magic-rules/#R6161e
#[inline(never)]
fn moving_with_replacements<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut proposal: Move<L>,
    statics: bool,
) -> Result<Move<L>, Full> {
    let slot = proposal.slot;
    let object = s.object_ref(slot);
    let mut applied: Fixed<Option<Source<L::Slot>>, MOST> = Fixed::new();
    let mut checked_copy = false;
    let mut copied = None;
    // The hand or library for which the owner declined to put a commander into the command
    // zone instead (see CR 903.9b), or that a merged commander's cards were parted for, so
    // that it is not offered again for the same destination.
    let mut declined = None;
    loop {
        let to = proposal.to;
        if to == Zone::Battlefield && !checked_copy {
            copied = entering_copy(s, t, sink, &proposal)?;
            checked_copy = true;
        }
        let mut found: Destinations<L::Slot> = Fixed::new();
        let mut add = |source, instead| {
            if applied.as_slice().contains(&Some(source)) {
                Ok(())
            } else {
                found.push(Some((source, instead)))
            }
        };
        for r in s.move_replacements(object) {
            if let Some(instead) = effect_destination(r, to) {
                add(Source::Effect(r), instead.into())?;
            }
        }
        if statics {
            for (permanent, ability, instead) in static_destinations(s, t, slot, to) {
                add(Source::Ability(permanent, ability), instead)?;
            }
            if to == Zone::Battlefield {
                entering_destinations(s, t, &proposal, copied, |source, zone| {
                    add(source, zone.into())
                })?;
            }
        }
        let commander = declined != Some(to) && crate::zones::command::replaces(s, slot, to);
        if commander {
            found.push(Some((Source::Commander, Zone::Command.into())))?;
        }
        let Some(&Some((_, instead))) = found.as_slice().first() else {
            break;
        };
        let choice = found.iter().flatten().any(|&(_, dest)| dest != instead);
        let instead = if choice {
            choose_destination(s, sink, slot, &found)?
        } else {
            instead
        };
        // See CR 903.9b: "This replacement effect may apply more than once to the same event.
        // This is an exception to rule 614.5." Optional, it asks its owner unless they just
        // chose it among others. A merged commander whose own card is no commander keeps its
        // destination, which is not offered again.
        if commander && instead.zone == Zone::Command {
            if choice || crate::zones::command::whether(s, sink, slot)? {
                proposal.to = crate::zones::command::part(s, sink, slot, to)?;
                proposal.entry.counters = None;
                declined = (proposal.to == to).then_some(to);
            } else {
                declined = Some(to);
            }
            continue;
        }
        for &(source, zone) in found.iter().flatten() {
            if zone == instead {
                applied.push(Some(source))?;
            }
        }
        proposal.to = instead.zone;
        proposal.entry.counters = instead.counter.map(|kind| (kind, L::Count::ONE));
    }
    if proposal.to == Zone::Battlefield {
        proposal.entry = entering(s, t, sink, proposal.slot, proposal.entry, copied)?;
    }
    Ok(proposal)
}

/// Offer one representative effect for each distinct result of the move.
fn choose_destination<L: Layout>(
    s: &State<L>,
    sink: &mut Sink<L>,
    slot: L::Slot,
    found: &Destinations<L::Slot>,
) -> Result<Destination, Full> {
    let mut destinations = Fixed::<Option<Destination>, MOST>::new();
    let mut options = <L::Queue<Opt<L>, OPTIONS>>::default();
    for &(source, destination) in found.iter().flatten() {
        if destinations.as_slice().contains(&Some(destination)) {
            continue;
        }
        destinations.push(Some(destination))?;
        let shown = match source {
            Source::Effect(_) | Source::Commander => slot,
            Source::Ability(permanent, _) => permanent,
        };
        options.push(Opt::Object(shown))?;
    }
    let Some(player) = s.controller_or_owner(slot) else {
        return Ok(destinations.as_slice()[0].expect("a competing replacement"));
    };
    let decision = Decision::options(
        player,
        DecisionKind::ChooseObject,
        options,
        Prompt::new(Purpose::Replace),
    );
    let index = answer(s, sink, &decision)?.index();
    Ok(destinations.as_slice()[usize::from(index)].expect("a chosen replacement"))
}

/// Where an entry of the Effects store puts an object that would be put into `to`, if it
/// applies: "exile it instead" of a graveyard, or a flashback cost's, which exiles the spell
/// wherever else it would go (see [CR 702.34a]): "If the flashback cost was paid, exile this card
/// instead of putting it anywhere else any time it would leave the stack."
///
/// [CR 702.34a]: https://yawgatog.com/resources/magic-rules/#R70234a
fn effect_destination(r: MoveReplacement, to: Zone) -> Option<Zone> {
    let applies = match r {
        MoveReplacement::ExileInsteadOfGraveyard => to == Zone::Graveyard,
        MoveReplacement::Flashback | MoveReplacement::ExileInsteadOfLeaving => to != Zone::Exile,
    };
    applies.then_some(Zone::Exile)
}

/// The replacement abilities the permanent in `p` has now ([`State::abilities`]) that `pick`
/// accepts, each with what `pick` read of its replacement, its place among the permanent's
/// abilities and the ability, in the order of the permanent's abilities. `pick` is asked first
/// and the ability's condition only of one it accepts ([`interpret::static_condition_holds`]),
/// so the cheap tests go in `pick`.
///
/// Those of the face that is up come first, then those of the cards under a merged permanent
/// (see [CR 702.140e]): "A mutated permanent has all abilities of each card and token that
/// represents it." The card table refuses a card that grants a replacement effect
/// (`TableError::Granted`), so none is granted.
///
/// [CR 702.140e]: https://yawgatog.com/resources/magic-rules/#R702140e
pub(crate) fn statics<'a, L: Layout, T>(
    s: &'a State<L>,
    t: &'a GameTable,
    p: L::Slot,
    mut pick: impl FnMut(&'static Ability, &'static Replacement) -> Option<T> + 'a,
) -> impl Iterator<Item = (ObjectAbility, &'static Ability, T)> + 'a {
    s.abilities(t, p).filter_map(move |(ability, a)| {
        if matches!(ability, ObjectAbility::Granted(_)) {
            return None;
        }
        let picked = pick(a, a.replacement()?)?;
        interpret::static_condition_holds(s, t, p, ability, a).then_some((ability, a, picked))
    })
}

/// Whether the permanent in `p` may have a replacement ability of `kind`: one of the face that
/// is up, or, of a merged permanent, of a card under it ([`statics`]). The faces under it are
/// read only in a game with a card that merges.
#[inline]
pub(crate) fn may_replace<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    p: L::Slot,
    kind: ReplacementKind,
) -> bool {
    s.definition(p).may_replace(t).replaces(kind)
        || (t.can(Capability::Merges) && merged_may_replace(s, t, p, kind))
}

/// [`may_replace`] for the cards under a merged permanent. Out of line: only a game with a
/// card that merges comes here.
#[cold]
#[inline(never)]
fn merged_may_replace<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    p: L::Slot,
    kind: ReplacementKind,
) -> bool {
    s.merged_faces_now(t, p).any(|(card, face)| {
        crate::definition::Definition::<L>::of_face(card, face)
            .may_replace(t)
            .replaces(kind)
    })
}

/// The replacement abilities of `kind` that the permanents on the battlefield have now and
/// `pick` accepts ([`statics`]), in the order of the battlefield, each with its permanent,
/// its place among that permanent's abilities, the ability and what `pick` read of it. `pick`
/// is given the permanent's slot, and is asked only of a permanent that may have such an
/// ability ([`may_replace`]).
pub(crate) fn replacements<'a, L: Layout, T: 'a>(
    s: &'a State<L>,
    t: &'a GameTable,
    kind: ReplacementKind,
    pick: impl Fn(L::Slot, &'static Ability, &'static Replacement) -> Option<T> + Copy + 'a,
) -> impl Iterator<Item = (L::Slot, ObjectAbility, &'static Ability, T)> + 'a {
    s.battlefield()
        .iter()
        .copied()
        .filter(move |&p| may_replace(s, t, p, kind))
        .flat_map(move |p| {
            statics(s, t, p, move |a, r| pick(p, a, r))
                .map(move |(ability, a, picked)| (p, ability, a, picked))
        })
}

/// The static abilities of permanents that replace the object in `slot` being put into `to`,
/// each with the zone it goes to instead, in the order of the battlefield: "If a card or token
/// would be put into a graveyard from anywhere, exile it instead." The filter is read for the
/// permanent's controller.
fn static_destinations<'a, L: Layout>(
    s: &'a State<L>,
    t: &'a GameTable,
    slot: L::Slot,
    to: Zone,
) -> impl Iterator<Item = (L::Slot, ObjectAbility, Destination)> + 'a {
    let put_into = move |_, a: &Ability, r: &Replacement| match *r {
        Replacement {
            replaces: Replaced::PutInto(objects, zone),
            rewrite: Rewrite::ToZone(instead),
        } if a.kind() == AbilityKind::Replacement && zone == to => Some((objects, instead.into())),
        Replacement {
            replaces: Replaced::PutInto(objects, zone),
            rewrite: Rewrite::ToZoneWithCounter(instead, counter),
        } if a.kind() == AbilityKind::Replacement && zone == to => Some((
            objects,
            Destination {
                zone: instead,
                counter: Some(counter),
            },
        )),
        _ => None,
    };
    replacements(s, t, ReplacementKind::Move, put_into).filter_map(
        move |(p, ability, a, (objects, instead))| {
            if !objects.matches(s, t, slot, s.controller(p), &s.words_of(p)) {
                return None;
            }
            crate::coverage::hit(a);
            Some((p, ability, instead))
        },
    )
}

/// Whether `spell`, about to move to `to`, is exiled instead by an entry of the Effects store
/// on it ([`effect_destination`]), for an instruction that takes a spell off the stack and
/// must know where its card goes before it moves.
pub(crate) fn exiled_instead<L: Layout>(s: &State<L>, spell: Spell<L>, to: Zone) -> bool {
    s.move_replacements(spell.into())
        .any(|r| effect_destination(r, to).is_some())
}

/// Whether a replacement effect's choice can come up ([CR 616.1]): an optional replacement
/// may apply during the next resolution or step, a replacement of draws whose instructions
/// may ask a question, or two replacements of damage whose order changes the result. The
/// engine runs each resolution and step that may meet such a choice on a copy of the state,
/// so the choice can pause it ([`crate::asking`]). A run that does not run
/// on the copy cannot pause, and takes the first candidate of any choice it meets ([`answer`]),
/// which declines an optional replacement.
///
/// This is the game-wide answer, which the engine reads before a step ends. Which step or
/// resolution may really ask is narrower for a card with miracle or dredge, which asks only as
/// a card is drawn ([`step_may_ask`], [`resolution_may_ask`]).
///
/// [CR 616.1]: https://yawgatog.com/resources/magic-rules/#R6161
///
/// A commander's owner may put it into the command zone instead of a hand or library
/// (`zones::command`), so every run of a game with commanders may ask
/// ([`commanders_may_ask`]).
#[inline]
pub(crate) fn may_ask<L: Layout>(t: &GameTable) -> bool {
    t.can_either(Capability::Miracle, Capability::Dredge)
        || may_ask_in_any_run(t)
        || commanders_may_ask::<L>(t)
}

/// Whether the game has commanders, any of which may be put into a hand or library during a
/// run, where its owner may choose the command zone instead (see CR 903.9b). False without a
/// test in a layout that keeps no command zone, which no game with commanders is dealt in.
#[inline]
fn commanders_may_ask<L: Layout>(t: &GameTable) -> bool {
    State::<L>::KEEPS_COMMAND_ZONE && t.has_commanders()
}

/// [`may_ask`] for every cause but miracle and dredge, each of which can come up in any run.
///
/// A replacement of draws by instructions ([`ReplacementKind::DrawInstructions`]) may ask
/// ("discards a card"), and the drawing player chooses the order of it and another
/// replacement of the draw ([`draw`]), so this holds in every game with a card that has one:
/// such a card may enter the battlefield during the run. So does a game with a card whose
/// static ability replaces damage ([`ReplacementKind::Damage`]), token creation
/// ([`ReplacementKind::Tokens`]) or counters being put ([`ReplacementKind::Counters`]): the
/// affected player chooses the order of replacements when different orders change the result
/// ([`damage`], [`tokens`], [`counters`]). A game whose cards have none of these pays one
/// AND. A replacement that exiles with a counter ([`ReplacementKind::MoveWithCounter`])
/// can compete with another replacement that exiles without that counter.
#[inline]
fn may_ask_in_any_run(t: &GameTable) -> bool {
    let replaces = t.replaces_any();
    replaces.replaces_any([
        ReplacementKind::DrawInstructions,
        ReplacementKind::Damage,
        ReplacementKind::Tokens,
        ReplacementKind::Counters,
        ReplacementKind::MoveWithCounter,
    ])
}

/// Whether the turn-based actions of the step that has just begun in `s` may meet a
/// replacement effect's choice ([`may_ask`]). `sink` is the sink they will run with.
///
/// A card with miracle asks only as it is drawn ([`crate::keywords::miracle::as_drawn`]), and
/// the only turn-based action that draws is the draw step's (see CR 504.1: "First, the active
/// player draws a card."). That draw asks only when the card on top of the active player's
/// library has miracle and is the first card they draw this turn
/// ([`crate::keywords::miracle::may_ask_on_next_draw`]). A replacement of draws whose
/// instructions may draw another card ([`ReplacementKind::DrawInstructions`]) makes every step
/// run on the copy already, and one that has a player win or lose instead draws no card. While
/// a replacement may change how many cards are drawn, or a replay of a save may bind another
/// card to the slot drawn, any draw step may ask. The untap step may ask too, because the engine begins the steps after it in the
/// same run when no player receives priority there (see CR 502.4). A card with dredge asks
/// only as a player draws too ([`dredge_may_ask_in_step`]). Every other step of a game
/// whose only such cards have miracle or dredge runs on the state itself, as in a game with
/// none.
#[inline]
pub(crate) fn step_may_ask<L: Layout>(s: &State<L>, t: &GameTable, sink: &Sink<L>) -> bool {
    may_ask_in_any_run(t)
        || commanders_may_ask::<L>(t)
        || (t.can(Capability::Miracle) && miracle_may_ask_in_step(s, t, sink))
        || (t.can(Capability::Dredge) && dredge_may_ask_in_step(s, t, sink))
}

/// [`step_may_ask`] for a card with dredge, which asks whether to dredge it instead of a draw
/// only from its owner's graveyard, with enough cards in their library
/// ([`draws::dredges`]; see [CR 702.52a]: "As long as you have at least N cards in your
/// library, if you would draw a card, you may instead mill N cards and return this card from
/// your graveyard to your hand"). The only turn-based action that draws is the draw step's
/// (see [CR 504.1]: "First, the active player draws a card."), and it draws first, before
/// anything could put a card with dredge into that graveyard. So the draw step asks only when
/// such a card is in the active player's graveyard now, or when a replacement may change how
/// many cards are drawn or a replay of a save may bind another card to the slot drawn. The
/// untap step may ask, because the steps after it begin in the same run (see CR 502.4).
///
/// [CR 702.52a]: https://yawgatog.com/resources/magic-rules/#R70252a
/// [CR 504.1]: https://yawgatog.com/resources/magic-rules/#R5041
#[cold]
#[inline(never)]
fn dredge_may_ask_in_step<L: Layout>(s: &State<L>, t: &GameTable, sink: &Sink<L>) -> bool {
    match s.turn().step() {
        TurnStep::Untap => true,
        TurnStep::Draw => {
            t.replaces_any().replaces(ReplacementKind::DrawCount)
                || crate::chance::replaying(sink)
                || !draws::dredges(s, t, s.turn().active()).is_empty()
        }
        TurnStep::Upkeep
        | TurnStep::PrecombatMain
        | TurnStep::BeginningOfCombat
        | TurnStep::DeclareAttackers
        | TurnStep::DeclareBlockers
        | TurnStep::FirstStrikeDamage
        | TurnStep::CombatDamage
        | TurnStep::EndOfCombat
        | TurnStep::PostcombatMain
        | TurnStep::End
        | TurnStep::Cleanup => false,
    }
}

/// [`step_may_ask`] for a card with miracle.
#[cold]
#[inline(never)]
fn miracle_may_ask_in_step<L: Layout>(s: &State<L>, t: &GameTable, sink: &Sink<L>) -> bool {
    match s.turn().step() {
        TurnStep::Untap => true,
        TurnStep::Draw => {
            t.replaces_any().replaces(ReplacementKind::DrawCount)
                || crate::chance::replaying(sink)
                || crate::keywords::miracle::may_ask_on_next_draw(s, t, s.turn().active())
        }
        TurnStep::Upkeep
        | TurnStep::PrecombatMain
        | TurnStep::BeginningOfCombat
        | TurnStep::DeclareAttackers
        | TurnStep::DeclareBlockers
        | TurnStep::FirstStrikeDamage
        | TurnStep::CombatDamage
        | TurnStep::EndOfCombat
        | TurnStep::PostcombatMain
        | TurnStep::End
        | TurnStep::Cleanup => false,
    }
}

/// Whether the resolution of `entry` may meet a choice it did not declare it asks: a
/// replacement effect's ([`may_ask`]; for a card with miracle, [`miracle_may_ask`]), a mana ability's choice while a spell is being cast in
/// the resolution ([`Capability::ManaAbilityChoices`]), or a choice a permanent makes as it
/// enters. Manual payment may also choose the order of mana replacements. Automatic payment
/// uses an outcome it already selected while planning the payment.
///
/// A permanent makes such a choice only through a replacement effect of its own entering,
/// "As this enters", "enter as a copy" or "If this would enter, you may [pay a cost]
/// instead" (see CR 614.12: "Such effects may come from the
/// permanent itself if they affect only that permanent"), or as an Aura that enters other
/// than by resolving as an Aura spell (see CR 303.4f: "If an Aura is entering the battlefield
/// under a player's control by any means other than by resolving as an Aura spell, ... that
/// player chooses what it will enchant"). So in a game with such a card
/// ([`Capability::ChoosesAsEnters`]), a spell or ability whose body, `ability`, may put a
/// permanent onto the battlefield may ask, and a permanent spell (`ability` is `None`) may ask
/// only when its own face makes such a choice ([`Capability::ChoosesAsSpellResolves`],
/// [`enters_choosing`]). Every other resolution runs on the state itself, as in a game with no
/// such card. A permanent with both a shield counter and a regeneration shield that an effect
/// would destroy asks its controller which replacement applies ([`destruction`]), so in a game
/// with shield counters ([`Capability::CounterReplacements`]) a resolution may ask while a
/// regeneration shield is on any permanent. A shield made earlier in the same resolution is
/// met with the first candidate. A game with none of them pays the ANDs [`may_ask`] does and
/// four more.
#[inline]
pub(crate) fn resolution_may_ask<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    ability: Option<&Ability>,
) -> bool {
    may_ask_in_any_run(t)
        || commanders_may_ask::<L>(t)
        || (t.can(Capability::Miracle) && miracle_may_ask(s, entry, ability))
        || (t.can(Capability::Dredge) && dredge_may_ask(ability))
        || (t.can(Capability::Splice) && crate::casting::splice::text_may_ask(s, t, entry))
        || (t.can_either(
            Capability::ManaAbilityChoices,
            Capability::ManaReplacementOrder,
        ) && (t.can(Capability::ManaAbilityChoices)
            || s.profile().payment == crate::profile::Payment::Manual))
        || (t.can(Capability::ChoosesAsEnters)
            && ability.is_some_and(|a| {
                a.may_enter_permanent() && body_may_enter_choosing(s, t, entry, a)
            }))
        || (t.can(Capability::ChoosesAsSpellResolves)
            && ability.is_none()
            && enters_choosing(s, t, entry))
        || (t.can(Capability::CounterReplacements) && s.has_regeneration_shields())
}

/// Whether resolving `entry`, whose body is `ability`, may ask whether to reveal a card with
/// miracle as it is drawn ([`crate::keywords::miracle::as_drawn`]). That is asked only of a
/// player drawing the first card they draw this turn (see CR 702.94a: "if it's the first card
/// you've drawn this turn"). So a body that makes no player draw cannot ask, and neither can
/// one in which only its controller draws ("you draw") once that player has drawn this turn.
/// A replacement of draws whose instructions may make another player draw
/// ([`ReplacementKind::DrawInstructions`]) makes every resolution run on the copy already, and
/// one that has a player win or lose instead draws no card. A permanent
/// spell (`ability` is `None`) draws nothing as it resolves.
#[inline]
fn miracle_may_ask<L: Layout>(
    s: &State<L>,
    entry: &StackEntry<L>,
    ability: Option<&Ability>,
) -> bool {
    match ability.map_or(Drawers::Nobody, Ability::drawers) {
        Drawers::Nobody => false,
        Drawers::Controller => s.counted(Count::CardsDrawn, entry.controller()).to_i64() == 0,
        Drawers::Anyone => true,
    }
}

/// Whether resolving a body, `ability`, may ask whether to dredge a card instead of a draw
/// (see [CR 702.52a]: "if you would draw a card, you may instead mill N cards and return this
/// card from your graveyard to your hand"). A body that makes no player draw cannot ask. One
/// that does may, whatever is in the graveyards now: it may put a card with dredge there before
/// it draws, as "Mill two cards, then draw a card" does. A permanent spell (`ability` is
/// `None`) draws nothing as it resolves.
///
/// [CR 702.52a]: https://yawgatog.com/resources/magic-rules/#R70252a
#[inline]
fn dredge_may_ask(ability: Option<&Ability>) -> bool {
    ability.is_some_and(|a| a.drawers() != Drawers::Nobody)
}

/// Whether a printed face is an Aura or has an entering replacement that asks its controller.
#[inline]
fn face_enters_choosing_or_aura(face: &crate::card::Face) -> bool {
    face.subtypes
        .read(&crate::card::Words::NONE)
        .contains(crate::card::Subtype::Aura)
        || face
            .abilities
            .iter()
            .any(|a| a.replacement().is_some_and(|r| r.rewrite.asks_as_enters()))
}

/// Whether `ability`'s body (which [`Ability::may_enter_permanent`] said may put a permanent
/// onto the battlefield) can actually put a permanent that chooses as it enters or an Aura
/// onto the battlefield for this `entry`.
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "checks printed faces of an entering permanent for entering replacements or Aura"
)]
fn body_may_enter_choosing<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    ability: &Ability,
) -> bool {
    let crate::card::Behavior::Data(effect) = ability.body() else {
        return true;
    };
    effect.any(&|e| {
        if !e.enters_itself() {
            return false;
        }
        if matches!(
            *e,
            crate::card::Effect::ReturnTransformed { under: None, .. }
        ) && entry.targets.is_empty()
        {
            t.def(entry.card())
                .faces
                .iter()
                .any(face_enters_choosing_or_aura)
        } else if matches!(
            *e,
            crate::card::Effect::CreateCopies {
                of: crate::card::Objects::Target(_),
                ..
            }
        ) {
            entry.targets.iter().any(|target| {
                target
                    .as_object()
                    .is_some_and(|obj| face_enters_choosing_or_aura(s.copiable(obj.slot).face(t)))
            })
        } else {
            true
        }
    })
}

/// Whether the permanent spell of `entry` has a replacement effect of its own entering that
/// asks its controller: a value it chooses as it enters ([`Rewrite::Choose`]), a permanent
/// it may enter as a copy of ([`Rewrite::EnterAsCopy`]) or a cost it enters only if they pay
/// ([`Rewrite::EntersUnless`]). Read from its copiable values, which
/// are what it enters with (see CR 614.12: "To determine which replacement effects apply and
/// how they apply, check the characteristics of the permanent as it would exist on the
/// battlefield"), as entering replacements are read (`entering`). An entry with no spell may ask.
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "a permanent spell has one printed face on the stack, the face it enters with"
)]
fn enters_choosing<L: Layout>(s: &State<L>, t: &GameTable, entry: &StackEntry<L>) -> bool {
    let Some(spell) = entry.spell() else {
        return true;
    };
    s.copiable(spell.slot)
        .face(t)
        .abilities
        .iter()
        .any(|a| a.replacement().is_some_and(|r| r.rewrite.asks_as_enters()))
}

/// The answer to a choice `d` asked below code that has no resolution to ask through: a
/// replacement effect's choice (CR 616.1), or a value a permanent chooses as it enters. One
/// answer is taken silently, except under [`Stops::Forced`]. Otherwise the run's record
/// answers it, or the run stops at it ([`crate::asking`]), returning [`Full`] for whoever
/// opened the run to tell apart. A run that cannot stop, which a choice no state could
/// foresee meets, takes the first candidate: declining, for an optional replacement.
pub(crate) fn answer<L: Layout>(
    s: &State<L>,
    sink: &mut Sink<L>,
    d: &Decision<L>,
) -> Result<Choice, Full> {
    debug_assert!(!d.is_empty(), "a choice with no candidate");
    if d.len() == 1 && s.profile().stops != Stops::Forced {
        return Ok(Choice(0));
    }
    let asking = &mut sink.asking;
    if let Some(c) = asking.recorded() {
        return Ok(c);
    }
    if asking.is_open() {
        return Err(asking.stop(d.clone()));
    }
    Ok(Choice(0))
}
