//! Echo ([CR 702.30]): a triggered ability that makes a player pay for a permanent again at
//! the first upkeep after it came under their control.
//!
//! [CR 702.30]: https://yawgatog.com/resources/magic-rules/#R70230
//!
//! The ability is [`Ability::echo`], a triggered ability of its controller's upkeep whose
//! intervening "if" is [`Condition::EchoDue`]. That condition reads a mark,
//! [`ObjectMarks::ECHO_DUE`], which this module sets on a permanent with echo as it enters the
//! battlefield or changes control, and clears from the active player's permanents as their
//! upkeep ends. A permanent that came under its controller's control during their upkeep
//! keeps the mark for the next one. The mark is written only in a game with
//! [`Capability::Echo`], so no other game pays for it. Its effect, [`KeywordEffect::Echo`],
//! asks the controller whether to pay the ability's cost, with [`Purpose::UnlessPays`].
//!
//! Implements: CR 702.30
//!
//! [`Ability::echo`]: vellum_card::Ability::echo
//! [`Condition::EchoDue`]: vellum_card::Condition::EchoDue
//! [`KeywordEffect::Echo`]: vellum_card::KeywordEffect::Echo
//! [`Purpose::UnlessPays`]: vellum_card::Purpose::UnlessPays

use vellum_card::{Effect, Objects};
use vellum_kernel::memos::ObjectMarks;
use vellum_kernel::reference::Permanent;

use crate::bitboard::Bitboard;
use crate::card::Flow;
use crate::casting::payment;
use crate::fixed::Full;
use crate::interpret::Run;
use crate::layout::Layout;
use crate::state::State;
use crate::table::{Capability, GameTable};

/// "If you don't, sacrifice it."
static SACRIFICE: Effect = Effect::Sacrifice(Objects::This);

/// [`KeywordEffect::Echo`](vellum_card::KeywordEffect::Echo) ([CR 702.30a]): "“Echo [cost]”
/// means “At the beginning of your upkeep, if this permanent came under your control since
/// the beginning of your last upkeep, sacrifice it unless you pay [cost].”" The cost is the
/// ability's own. A player who can't pay is not asked (see CR 118.3), and a permanent that
/// has left the battlefield is neither paid for nor sacrificed.
///
/// [CR 702.30a]: https://yawgatog.com/resources/magic-rules/#R70230a
#[cold]
#[inline(never)]
pub(crate) fn instruction<L: Layout>(run: &mut Run<'_, '_, L>) -> Flow {
    if run.permanents(Objects::This).slots().is_empty() {
        return run.carry_out_or_nothing(None);
    }
    // The question is about the permanent the payment keeps.
    let about = run.scene().objects(Objects::This);
    let (game, resolution) = run.resolving();
    let (cost, player) = (resolution.ability.cost(), resolution.controller());
    let paid = payment::may_pay(game, resolution, player, cost.mana, payment::UNLESS, about)?;
    run.carry_out_or_nothing((!paid).then_some(&SACRIFICE))
}

/// Marks `permanent`, which just entered the battlefield, as owing its echo cost if it has echo:
/// it has come under its controller's control (CR 702.30a). One test of the table in a game
/// without [`Capability::Echo`].
///
/// # Errors
///
/// If the permanent had no status and the memo store has no room.
#[inline]
pub(crate) fn entered<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    permanent: Permanent<L>,
) -> Result<(), Full> {
    if t.can(Capability::Echo) {
        came_under_control(s, t, permanent)?;
    }
    Ok(())
}

/// Marks `permanent`, which just entered the battlefield or came under another player's
/// control, as owing its echo cost, if it has echo: it "came under your control since the
/// beginning of your last upkeep" (CR 702.30a). Called only in a game with
/// [`Capability::Echo`].
///
/// # Errors
///
/// If the permanent had no status and the memo store has no room.
#[cold]
#[inline(never)]
pub(crate) fn came_under_control<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    permanent: Permanent<L>,
) -> Result<(), Full> {
    debug_assert!(t.can(Capability::Echo));
    let slot = permanent.slot();
    if has_echo(s, t, slot) {
        s.mark(slot, ObjectMarks::ECHO_DUE)?;
    }
    Ok(())
}

/// Whether the permanent in `slot` has an echo ability now.
#[allow(
    clippy::disallowed_methods,
    reason = "echo is printed on the face the permanent has; no card grants it"
)]
fn has_echo<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    let face = s.copiable(slot).face(t);
    face.abilities.iter().any(vellum_card::Ability::is_echo)
}

/// The control changes the state-based check found that a static ability made, read before
/// and after [`State::note_control_changes`]: each permanent with echo that it has just made
/// not continuously controlled came under its new controller's control now.
///
/// # Errors
///
/// If the memo store had no room.
#[cold]
#[inline(never)]
pub(crate) fn note_control_changes<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    let before: Bitboard<L::Slot> = (s.battlefield().iter().copied())
        .filter(|&slot| s.object(slot).is_summoning_sick())
        .collect();
    s.note_control_changes()?;
    let mut i = 0;
    while i < s.battlefield().len() {
        let slot = s.battlefield()[i];
        if !before.contains(slot)
            && s.object(slot).is_summoning_sick()
            && let Some(permanent) = s.permanent_at(slot)
        {
            came_under_control(s, t, permanent)?;
        }
        i += 1;
    }
    Ok(())
}

/// Clears the echo marks of the active player's permanents as their upkeep ends: each one
/// that has been under their control continuously since the turn began came under their
/// control before this upkeep began, so it no longer came under their control "since the
/// beginning of your last upkeep" at the next one (CR 702.30a). A permanent that came under
/// their control during this upkeep keeps its mark. Called only in a game with
/// [`Capability::Echo`].
#[cold]
#[inline(never)]
pub(crate) fn upkeep_ends<L: Layout>(s: &mut State<L>) {
    let marked = s.marked(ObjectMarks::ECHO_DUE);
    if marked.is_empty() {
        return;
    }
    let active = s.turn().active();
    let mut i = 0;
    while i < s.battlefield().len() {
        let slot = s.battlefield()[i];
        if marked.contains(slot)
            && s.controller(slot) == active
            && !s.object(slot).is_summoning_sick()
        {
            s.unmark(slot, ObjectMarks::ECHO_DUE);
        }
        i += 1;
    }
}
