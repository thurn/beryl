//! A process carried out again and again ([`Effect::Repeat`]): "You may repeat this process
//! any number of times", or "If [condition], repeat this process".
//!
//! Nothing is kept between passes but what the game keeps. A pass's question pauses the
//! resolution like any other, and the run after replays every pass before it with the
//! answers on the record (see CR 608.2c, in the parent module), so each answer takes one
//! entry of the record and a record that runs out of room stops the game in `Small` for it
//! to go on in `Large`. A seat that answers inline, as a rollout's, is asked as each pass
//! ends and runs each pass once.
//!
//! Implements: none. It repeats instructions that other modules carry out.

use vellum_card::{Effect, Players, Prompt, Purpose, Stop as Until};

use crate::bitboard::Bitboard;
use crate::card::Flow;
use crate::interpret::choices;
use crate::interpret::run::Run;
use crate::layout::Layout;

/// The question asked before each further pass of a [`Until::PlayerChooses`] repeat.
const REPEAT: Prompt = Prompt::new(Purpose::Repeat);

/// [`Effect::Repeat`]: `body` once, then again until `stop` ends it. Before each further pass
/// the player is asked, or the condition is read with what the pass before did. A repeat
/// with an action carries it out and attempts the next pass. Other repeats stop when the
/// first instruction would do nothing ([`starts_with_nothing`]). A player brought to 0 life
/// by a pass loses as a state-based action after resolution. The outcome is the last pass's.
#[cold]
#[inline(never)]
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    player: Players,
    body: &'static Effect,
    stop: Until,
) -> Flow {
    run.carry_out(body)?;
    loop {
        if let Some(condition) = stop.condition()
            && !run.scene().try_holds(condition)?
        {
            return Ok(());
        }
        if let Some(action) = stop.action() {
            // See CR 609.3: "If an effect attempts to do something impossible, it does only
            // as much as possible." An impossible action does not stop the next pass.
            run.carry_out(action)?;
        } else if starts_with_nothing(run, body) {
            return Ok(());
        }
        if let Until::PlayerChooses = stop {
            let Some(player) = run.one(player) else {
                return Ok(());
            };
            let (game, resolution) = run.resolving();
            if !choices::yes_no(game, resolution, player, REPEAT, Bitboard::EMPTY)? {
                return Ok(());
            }
        }
        run.carry_out(body)?;
    }
}

/// Whether the first instruction of `effect` names objects to act on and none are there now,
/// as a reveal of the top card of an empty library: then a pass can't begin
/// (see [CR 609.3](https://yawgatog.com/resources/magic-rules/#R6093)): "If an effect attempts to
/// do something impossible, it does only as much as possible." An instruction that names no
/// objects, as a draw, is always begun.
fn starts_with_nothing<L: Layout>(run: &Run<'_, '_, L>, effect: &'static Effect) -> bool {
    if let Effect::Sequence([first, ..]) = effect {
        return starts_with_nothing(run, first);
    }
    effect
        .operands()
        .objects
        .is_some_and(|objects| run.scene().objects(*objects).is_empty())
}
