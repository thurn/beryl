//! A destruction proposed before it happens, and the replacement effects that modify it:
//! regeneration ([CR 614.8]): "Regeneration is a destruction-replacement effect. The word
//! “instead” doesn't appear on the card but is implicit in the definition of regeneration."
//! And the replacement effect of shield counters (see [CR 122.1c]): "If this permanent would be
//! destroyed as the result of an effect, instead remove a shield counter from it".
//!
//! Implements: CR 614.8
//!
//! [CR 614.8]: https://yawgatog.com/resources/magic-rules/#R6148
//! [CR 122.1c]: https://yawgatog.com/resources/magic-rules/#R1221c

use crate::bitboard::Bitboard;
use crate::decision::{Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::game::Game;
use crate::layout::{Layout, Queue};
use crate::replacement::event::{self, Sink};
use crate::state::{CounterKind, State};
use crate::table::{Capability, GameTable};
use vellum_card::prompt::Purpose;
use vellum_card::{Prompt, Regeneration};
use vellum_kernel::Number as _;
use vellum_kernel::reference::{Permanent, Permanents};

/// Of `permanents`, which a destruction would put into their owners' graveyards, those still
/// destroyed after its replacement effects: a regeneration shield saves each permanent it is
/// on ([`regenerate_any`]), unless `regeneration` forbids it (see [CR 701.19c]): effects that say a
/// permanent can't be regenerated "cause regeneration shields to not be applied." With
/// `by_effect`, the destruction is the result of an effect rather than a state-based action,
/// and a shield counter saves each permanent it is on ([`with_shield_counters`]). With no
/// shield on any permanent and no card in the game that uses shield counters, two ANDs.
///
/// [CR 701.19c]: https://yawgatog.com/resources/magic-rules/#R70119c
#[inline]
pub(crate) fn destruction<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanents: Permanents<L>,
    regeneration: Regeneration,
    by_effect: bool,
) -> Result<Bitboard<L::Slot>, Full> {
    if by_effect && t.can(Capability::CounterReplacements) {
        return with_shield_counters(s, t, sink, permanents, regeneration);
    }
    if regeneration == Regeneration::Forbidden || !s.has_regeneration_shields() {
        return Ok(permanents.slots());
    }
    Ok(permanents.slots() & !regenerate_any(s, t, sink, permanents)?)
}

/// [`destruction`] by an effect in a game with a card that uses shield counters: each of
/// `permanents` with a shield counter on it loses one counter instead of being destroyed
/// (see [CR 122.1c]), "If this permanent would be destroyed as the result of an effect, instead
/// remove a shield counter from it". That works whether or not the permanent can be
/// regenerated, and removes one counter however many it has. A permanent with both a shield
/// counter and a regeneration shield that may apply has two replacement effects of its
/// destruction, and its controller chooses which applies ([CR 616.1]): "the affected object's
/// controller (or its owner if it has no controller) or the affected player chooses one to
/// apply". The one applied saves it, so the other is left. Out of line: only such a game
/// comes here.
///
/// [CR 122.1c]: https://yawgatog.com/resources/magic-rules/#R1221c
/// [CR 616.1]: https://yawgatog.com/resources/magic-rules/#R6161
#[cold]
#[inline(never)]
fn with_shield_counters<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanents: Permanents<L>,
    regeneration: Regeneration,
) -> Result<Bitboard<L::Slot>, Full> {
    let countered =
        (permanents.slots()).filter(|slot| !s.counters_of(slot, CounterKind::Shield).is_zero());
    let regenerates = regeneration == Regeneration::Allowed && s.has_regeneration_shields();
    let shielded = if regenerates {
        (permanents.slots()).filter(|slot| s.permanent_at(slot).is_some_and(|p| s.is_shielded(p)))
    } else {
        Bitboard::EMPTY
    };
    let saved = countered | shielded;
    // In battlefield order, never slot order: the events are seen in this order.
    let mut left = s.permanents_in(saved);
    while let Some(permanent) = s.next_permanent(&mut left) {
        let slot = permanent.slot();
        let counter = countered.contains(slot)
            && (!shielded.contains(slot) || removes_counter(s, sink, slot)?);
        if counter {
            let mut game = Game::new(&mut *s, t, &mut *sink);
            let one = <L::Count as vellum_kernel::Number>::ONE;
            let object = permanent.into();
            crate::zones::counters::remove_from_object(
                &mut game,
                object,
                CounterKind::Shield,
                one,
            )?;
        } else {
            regenerate(s, t, sink, permanent)?;
        }
    }
    Ok(permanents.slots() & !saved)
}

/// Whether the controller of the permanent in `slot`, which has both a shield counter and a
/// regeneration shield, applies the shield counter's replacement effect to its destruction
/// ([`Purpose::Replace`]): choosing the permanent applies the counter's, and declining applies
/// a regeneration shield.
fn removes_counter<L: Layout>(
    s: &State<L>,
    sink: &mut Sink<L>,
    slot: L::Slot,
) -> Result<bool, Full> {
    let mut options = <L::Queue<Opt<L>, OPTIONS>>::default();
    options.push_bounded(Opt::Object(slot));
    options.push_bounded(Opt::Done);
    let d = Decision::options(
        s.controller(slot),
        DecisionKind::ChooseObject,
        options,
        Prompt::new(Purpose::Replace),
    );
    let c = super::answer(s, sink, &d)?;
    Ok(d.candidates.option(c) == Some(Opt::Object(slot)))
}

/// Of `permanents`, which a destruction that may be replaced would destroy, regenerates
/// each that has a regeneration shield, in the order they entered the battlefield, and
/// returns those regenerated: the destruction leaves them where they are. With no shield on
/// any permanent, one AND for each.
fn regenerate_any<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanents: Permanents<L>,
) -> Result<Bitboard<L::Slot>, Full> {
    let shielded =
        (permanents.slots()).filter(|slot| s.permanent_at(slot).is_some_and(|p| s.is_shielded(p)));
    // In battlefield order, never slot order: the taps' events are seen in this order.
    let mut left = s.permanents_in(shielded);
    while let Some(permanent) = s.next_permanent(&mut left) {
        regenerate(s, t, sink, permanent)?;
    }
    Ok(shielded)
}

/// Uses up a shield on `permanent` in place of destroying it (see [CR 701.19a]): "The next time
/// [permanent] would be destroyed this turn, instead remove all damage marked on it and its
/// controller taps it. If it's an attacking or blocking creature, remove it from combat."
/// The tap is the one event: removing damage and leaving combat have none.
///
/// [CR 701.19a]: https://yawgatog.com/resources/magic-rules/#R70119a
fn regenerate<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
) -> Result<(), Full> {
    let used = s.use_regeneration_shield(permanent);
    debug_assert!(used, "a permanent regenerated with no shield");
    s.remove_damage(permanent);
    let o = s.object(permanent.slot());
    if o.is_attacking() || o.is_blocking() {
        s.remove_from_combat(permanent);
    }
    event::set_tapped(s, t, sink, permanent, true)
}
