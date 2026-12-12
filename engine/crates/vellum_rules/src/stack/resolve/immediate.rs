//! Carrying out at once what an entry put on the stack only to be paid for says: a special
//! action's effect, which doesn't use the stack.
//!
//! Implements: none. Runs a body as resolving the stack's top does, for the special actions.

use crate::card::Ability;
use crate::fixed::Full;
use crate::layout::Layout;
use crate::replacement::event::Sink;
use crate::state::State;
use crate::table::GameTable;

use super::{Run, rewind, run, unwind};

/// Takes the top of the stack off and carries out its effect now, as a resolution would but
/// with no player passing first and no question asked: no special action's effect asks one.
pub(crate) fn carry_out_top<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    let entry = s.stack().last().expect("the entry to carry out");
    let ability = entry.ability_in(t);
    debug_assert!(
        !ability.is_some_and(Ability::asks),
        "a special action's effect asks no question"
    );
    let payment = rewind(s, sink);
    let ran = run(
        s,
        t,
        sink,
        None,
        Run {
            record: &[],
            random: 0,
            open: false,
        },
        ability,
    );
    unwind(s, sink, payment);
    let paused = ran?;
    debug_assert!(
        paused.is_none() || s.outcome().is_some(),
        "a special action paused"
    );
    Ok(())
}
