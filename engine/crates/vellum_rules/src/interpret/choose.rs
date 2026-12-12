//! Object selection by [`vellum_card::Effect::Choose`] and [`vellum_card::Effect::ChooseAtRandom`].
//! These instructions find the candidates and pass the selected object to the next instruction
//! in an [`Outcome`]. Player choices are asked through [`super::choices`].
//!
//! Implements: none. The resolution choice rule belongs to the choices module.

use vellum_card::{Objects, Players, Prompt, Purpose};

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::filter::Filter;
use crate::fixed::Full;
use crate::interpret::choices::{hidden_pick, may_pick, pick};
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::replacement::event::Event;

/// [`vellum_card::Effect::Choose`] asks the player to pick an object while applying the effect
/// (see [CR 608.2d]): "the player announces these while applying the effect." An ordinary
/// pick uses [`pick`], or [`may_pick`] when the player may decline. With no candidates only a
/// [`hidden_pick`] is asked. The outcome is the object chosen.
///
/// [CR 608.2d]: https://yawgatog.com/resources/magic-rules/#R6082d
pub(super) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    player: Players,
    among: Objects,
    prompt: Prompt,
    (optional, hidden): (bool, bool),
) -> Result<Outcome<L>, Stop> {
    let candidates = run.scene().objects(among);
    let Some(player) = run.one(player) else {
        return Ok(Outcome::NOTHING);
    };
    // Cards a filter chooses in a zone are named by it ("Put an artifact, creature,
    // enchantment, or land card onto the battlefield?").
    let described = match among {
        Objects::InZoneOf { filter, .. } | Objects::Matching(_, filter) => filter,
        Objects::This
        | Objects::Target(_)
        | Objects::AttachedTo
        | Objects::Those
        | Objects::Each
        | Objects::LastOfThose
        | Objects::TriggeredOn
        | Objects::TriggeredOnIn(_)
        | Objects::ExiledWithThis
        | Objects::Pair
        | Objects::LibraryTop { .. }
        | Objects::ExceptThose(_)
        | Objects::PutOntoBattlefieldWithThis
        | Objects::Convoked
        | Objects::DrawnThisTurn(_)
        | Objects::Carried
        | Objects::CarriedYouControl
        | Objects::All { .. }
        | Objects::CardsIn { .. }
        | Objects::Everywhere(_)
        | Objects::Paid(_)
        | Objects::Other(_) => Filter::Any,
    };
    if hidden {
        let (game, resolution) = run.resolving();
        let chosen = resolution.described_by(described, |resolution| {
            hidden_pick(game, resolution, player, candidates, prompt)
        })?;
        return Ok(chosen.map_or(Outcome::NOTHING, |slot| Outcome {
            hidden: true,
            ..Outcome::acted_on(run.state(), Bitboard::single(slot))
        }));
    }
    if candidates.is_empty() {
        return Ok(Outcome::NOTHING);
    }
    let (game, resolution) = run.resolving();
    let chosen = resolution.described_by(described, |resolution| {
        if optional {
            may_pick(game, resolution, player, candidates, prompt)
        } else {
            pick(game, resolution, player, candidates, prompt).map(Some)
        }
    })?;
    Ok(chosen.map_or(Outcome::NOTHING, |slot| {
        if game.sink.records_resolution()
            && prompt.purpose == Purpose::Choose
            && (candidates & !game.state.permanents().slots()).is_empty()
        {
            game.sink.note(Event::PermanentAffected {
                object: game.state.object_ref(slot),
                controller: game.state.controller(slot),
                source_controller: resolution.entry.controller(),
                impact: None,
            });
        }
        Outcome::acted_on(game.state, Bitboard::single(slot))
    }))
}

/// [`vellum_card::Effect::ChooseAtRandom`] picks one object uniformly at random from `among`,
/// or nothing if `among` is empty (see [CR 609.3]): "it does only as much as possible."
/// The outcome is the chosen object.
///
/// [CR 609.3]: https://yawgatog.com/resources/magic-rules/#R6093
pub(super) fn at_random_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    among: Objects,
) -> Result<Outcome<L>, Full> {
    let candidates = run.scene().objects(among);
    if candidates.is_empty() {
        return Ok(Outcome::NOTHING);
    }
    let game = run.game();
    let chosen = crate::chance::pick_at_random(game.state, game.table, game.sink, candidates)?;
    let chosen = crate::zones::tokens::stack::split_one(game.state, chosen)?;
    Ok(Outcome::acted_on(run.state(), Bitboard::single(chosen)))
}
