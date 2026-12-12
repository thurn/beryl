//! The instructions that keyword actions and keyword abilities define
//! ([`KeywordEffect`]), reached from the interpreter's one arm for
//! [`vellum_card::Effect::Keyword`]. Each has its own module here.
//!
//! Implements: CR 701.30, CR 701.36, CR 701.39, CR 701.48, CR 701.50, CR 701.53, CR 701.68a, CR 701.68c, CR 702.95, CR 702.110, CR 702.112, CR 702.123, CR 702.171

mod attached;
mod blight;
mod bolster;
mod clash;
mod connive;
mod exploit;
mod fabricate;
mod incubate;
mod learn;
mod pair;
mod populate;
mod renown;
mod saddle;

use vellum_card::{KeywordEffect, Objects};

use crate::card::Stop;
use crate::fixed::Full;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::replacement::event::Reason;
use crate::state::{Continuous, Duration, MoveReplacement, Zone};
use crate::zones;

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
        KeywordEffect::Blight { player, count } => blight::instruction(run, player, count),
        KeywordEffect::Populate { player } => populate::instruction(run, player),
        KeywordEffect::Incubate {
            player,
            count,
            token,
        } => incubate::instruction(run, player, count, token),
        KeywordEffect::CreateAttached { player, token, to } => {
            attached::instruction(run, player, token, to)
        }
        KeywordEffect::ExileFaceDown(objects) => Ok(exile_face_down(run, objects)?),
        KeywordEffect::Connive { objects, count } => connive::instruction(run, objects, count),
        KeywordEffect::Learn(players) => learn::instruction(run, players),
        KeywordEffect::Clash { opponent } => clash::instruction(run, opponent),
        KeywordEffect::Exploit => exploit::instruction(run),
        KeywordEffect::Fabricate { count, token } => fabricate::instruction(run, count, token),
        KeywordEffect::ExiledIfItLeaves(objects) => Ok(exiled_if_it_leaves(run, objects)?),
        KeywordEffect::BecomeRenowned(objects) => Ok(renown::instruction(run, objects)?),
        KeywordEffect::Pair { with } => pair::instruction(run, with),
        KeywordEffect::BecomeSaddled(objects) => Ok(saddle::instruction(run, objects)?),
        KeywordEffect::Echo => {
            crate::keywords::echo::instruction(run)?;
            Ok(run.outcome())
        }
    }
}

/// [`KeywordEffect::ExileFaceDown`]: "Exile [objects] face down" (see CR 406.3). The outcome is
/// the cards that are in exile, as an exile's is.
fn exile_face_down<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Result<Outcome<L>, Full> {
    let objects = run.elsewhere_than(objects, Zone::Exile);
    if objects.is_empty() {
        return Ok(Outcome::NOTHING);
    }
    run.remember(objects)?;
    let found = run.with_piles(objects);
    let taker = run.taker();
    zones::exile_face_down_by(run.game(), taker, objects, Reason::Exile)?;
    Ok(run.now_in(found, Zone::Exile))
}

/// [`KeywordEffect::ExiledIfItLeaves`]: "If [permanents] would leave the battlefield, exile
/// [them] instead of putting [them] anywhere else", as unearth says (see CR 702.84a). Each
/// permanent gets an Effects-store entry whose move replacement every later move of it from
/// the battlefield applies (see CR 614.1a). The entry is on the object, so it ends when the
/// permanent leaves, and a permanent that comes back is a new object without it (see CR 400.7).
/// The outcome is the one carried in, so the instructions after name the same permanents.
fn exiled_if_it_leaves<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Result<Outcome<L>, Full> {
    let permanents = run.in_game_order(run.permanents(objects).slots())?;
    let source = run.resolution().entry.card();
    for &slot in permanents.as_slice() {
        let object = run.state().object_ref(slot);
        let goes = Continuous::Move(object, MoveReplacement::ExileInsteadOfLeaving);
        run.game()
            .state
            .start_effect(source, goes, Duration::Indefinite)?;
    }
    Ok(run.outcome())
}
