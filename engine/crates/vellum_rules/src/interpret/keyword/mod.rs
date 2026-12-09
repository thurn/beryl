//! The instructions that keyword actions and keyword abilities define
//! ([`KeywordEffect`]), reached from the interpreter's one arm for
//! [`vellum_card::Effect::Keyword`]. Each has its own module here.
//!
//! Implements: CR 701.39

mod bolster;

use vellum_card::KeywordEffect;

use crate::card::Stop;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;

/// Carries out one keyword-defined instruction. Out of line, so that a game whose cards use
/// none of them compiles no more into the interpreter's hot match than one call.
#[cold]
#[inline(never)]
pub(crate) fn keyword<L: Layout>(
    run: &mut Run<'_, '_, L>,
    effect: &KeywordEffect,
) -> Result<Outcome<L>, Stop> {
    match *effect {
        KeywordEffect::Bolster { player, count } => bolster::instruction(run, player, count),
        // The definition check refuses both until face-down exile and unearth are built.
        KeywordEffect::ExileFaceDown(_) | KeywordEffect::ExiledIfItLeaves(_) => {
            crate::interpret::no_primitive(effect)
        }
    }
}
