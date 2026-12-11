//! Whether a step or a resolution may meet the choice of a card with miracle or dredge, each
//! of which asks only as a card is drawn ([`super::step_may_ask`],
//! [`super::resolution_may_ask`]).
//!
//! Implements: none. Narrows when its parent module's replacement choices can come up.

use crate::card::{Ability, Drawers};
use crate::layout::Layout;
use crate::replacement::event::{ReplacementKind, Sink};
use crate::state::{Count, StackEntry, State, TurnStep};
use crate::table::GameTable;
use vellum_kernel::Number as _;

/// [`super::step_may_ask`] for a card with dredge, which asks whether to dredge it instead of a draw
/// only from its owner's graveyard, with enough cards in their library
/// ([`super::dredges`]; see [CR 702.52a]: "As long as you have at least N cards in your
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
pub(super) fn dredge_may_ask_in_step<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    sink: &Sink<L>,
) -> bool {
    match s.turn().step() {
        TurnStep::Untap => true,
        TurnStep::Draw => {
            t.replaces_any().replaces(ReplacementKind::DrawCount)
                || crate::chance::replaying(sink)
                || !super::dredges(s, t, s.turn().active()).is_empty()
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

/// [`super::step_may_ask`] for a card with miracle.
#[cold]
#[inline(never)]
pub(super) fn miracle_may_ask_in_step<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    sink: &Sink<L>,
) -> bool {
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
pub(super) fn miracle_may_ask<L: Layout>(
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
pub(super) fn dredge_may_ask(ability: Option<&Ability>) -> bool {
    ability.is_some_and(|a| a.drawers() != Drawers::Nobody)
}
