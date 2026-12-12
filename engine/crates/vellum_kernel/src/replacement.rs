//! Replacement effects of static abilities: which of them the engine applies.
//!
//! A replacement says what it replaces ([`Replaced`]) and what happens instead
//! ([`Rewrite`]). [`check`] accepts the pairs the rules have code for and refuses the rest, and
//! a game's card table is built only from cards it accepts
//! ([`crate::table::TableError::Replacement`]). The rules then read what was accepted, with no
//! case for what was refused.
//!
//! A replacement of a draw says what happens instead as an [`Effect`]: a player winning or
//! losing the game, which the rules do directly, or instructions the rules carry out as a
//! resolution would ([`instead_of_drawing`]).
//!
//! Implements: none. Checks whether the engine supports a replacement effect definition.

use vellum_card::{
    Ability, Behavior, CardDef, Draws, Effect, Players, Replaced, Replacement, Rewrite, Zone,
};

use crate::event::{ReplacementKind, Replaces};
use crate::filter::reads;

/// Why the engine cannot apply a replacement effect: the part of it no code reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreplaced {
    /// The rules have no code for this rewrite of this event.
    Rewrite,
    /// A draw is replaced by a Rust body, which the rules cannot run in place of a draw.
    Instead,
    /// Players are read for other than "you", "each opponent" and "each player": a static
    /// ability has no targets, and nothing before it to name one.
    Players,
}

/// What a replacement of a draw has happen instead, as the engine does it.
#[derive(Clone, Copy, Debug)]
pub enum Instead {
    /// These players win the game.
    Win(Players),
    /// These players lose the game.
    Lose(Players),
    /// The ability's body is carried out, as a resolution carries out instructions, with
    /// "that player" the player who would have drawn: "that player discards a card instead".
    Instructions,
}

/// What `ability`, a replacement of draws ([`Replaced::Draw`]), has happen instead of a draw,
/// or why the engine cannot do it. The players are read for the permanent's controller
/// ([`crate::filter::is_for`]).
pub fn instead_of_drawing(ability: &Ability) -> Result<Instead, Unreplaced> {
    let (instead, players) = match ability.body() {
        Behavior::Data(&Effect::WinGame(players)) => (Instead::Win(players), players),
        Behavior::Data(&Effect::LoseGame(players)) => (Instead::Lose(players), players),
        Behavior::Data(_) => return Ok(Instead::Instructions),
        Behavior::Custom(_) => return Err(Unreplaced::Instead),
    };
    match players {
        Players::You | Players::EachOpponent | Players::EachPlayer => Ok(instead),
        Players::Target(_)
        | Players::ControllerOf(_)
        | Players::OwnerOf(_)
        | Players::Enchanted
        | Players::ThatPlayer
        | Players::DefendingPlayer
        | Players::GiftRecipient
        | Players::SubgameNonwinners
        | Players::EachOther(_) => Err(Unreplaced::Players),
    }
}

/// Whether `ability` replaces draws.
#[inline]
pub fn replaces_draws(ability: &Ability) -> bool {
    ability.replaces_draws()
}

/// The kinds of event the static abilities of a card's faces replace ([`Replaces`]), or the
/// first replacement of its faces the engine cannot apply. A replacement of how its own
/// permanent enters is found from the entering object's face, so it adds no kind.
#[allow(
    clippy::too_many_lines,
    reason = "every pair of event and rewrite is classified explicitly"
)]
pub(crate) fn check(def: &CardDef) -> Result<Replaces, Unreplaced> {
    let mut mask = Replaces::NONE;
    for ability in def.faces.iter().flat_map(|face| face.abilities) {
        let Some(&Replacement { replaces, rewrite }) = ability.replacement() else {
            continue;
        };
        match (replaces, rewrite) {
            (
                Replaced::ThisEnters,
                Rewrite::EntersTapped
                | Rewrite::EntersPrepared
                | Rewrite::Sunburst
                | Rewrite::EntersTappedUnlessFewLands(_)
                | Rewrite::EntersTappedUnlessYouControl(..)
                | Rewrite::EntersTappedUnlessPayLife(_)
                | Rewrite::EntersWithCounters(..)
                | Rewrite::Choose(..)
                | Rewrite::Devour { .. }
                | Rewrite::EnterAsCopy { .. },
            )
            // Madness works from a hand, as its card is discarded: the discard reads the face of
            // each card it moves, in a game with an option that supplies a triggered ability
            // ([`crate::table::Capability::CastResolutionTriggers`]).
            | (Replaced::Discarded, Rewrite::Madness) => {}
            // The engine pays a discard from the hand or a sacrifice, of a number of objects.
            (Replaced::ThisEnters, Rewrite::EntersUnless { cost, .. })
                if cost.paid_to_enter().is_some() => {}
            (Replaced::Draw(players, _), Rewrite::Instead) => {
                if !reads(&players) {
                    return Err(Unreplaced::Players);
                }
                mask = mask | ReplacementKind::Draw;
                if let Instead::Instructions = instead_of_drawing(ability)? {
                    mask = mask | ReplacementKind::DrawInstructions;
                }
            }
            (Replaced::DrawOfAny(players), Rewrite::Plus(n)) if n > 0 => {
                if !reads(&players) {
                    return Err(Unreplaced::Players);
                }
                mask = mask | ReplacementKind::DrawCount;
            }
            // "If this card would be put into a graveyard from anywhere, reveal it and shuffle it
            // into its owner's library instead": a move of the card's own, read from its face
            // wherever it is, which the card's face says may replace a move.
            (Replaced::ThisPutInto(zone), Rewrite::RevealAndShuffleIntoLibrary)
                if zone != Zone::Library =>
            {
                mask = mask | ReplacementKind::Move | ReplacementKind::MoveChoice;
            }
            (Replaced::PutInto(_, zone), Rewrite::ToZone(instead)) if zone != instead => {
                mask = mask | ReplacementKind::Move;
            }
            (Replaced::PutInto(_, zone), Rewrite::ToZoneWithCounter(Zone::Exile, _))
                if zone != Zone::Exile =>
            {
                mask = mask | ReplacementKind::Move | ReplacementKind::MoveChoice;
            }
            // Entering is a move to the battlefield, replaced as the move's destination is.
            (Replaced::Enters { .. }, Rewrite::ToZone(instead)) if instead != Zone::Battlefield => {
                mask = mask | ReplacementKind::Move;
            }
            // Dredge works from a graveyard, not the battlefield, so it adds no kind to the
            // mask the layers fold over permanents: the game's table says whether any card has
            // it ([`crate::table::Capability::Dredge`]).
            (Replaced::Draw(Players::You, Draws::Each), Rewrite::Dredge(n)) if n > 0 => {}
            (Replaced::BeginTurn, Rewrite::MaySkipTurnToUntap) => {
                mask = mask | ReplacementKind::BeginTurn;
            }
            (Replaced::Damage, Rewrite::Multiply(n)) if n > 1 => {
                mask = mask | ReplacementKind::Damage;
            }
            (Replaced::DamageTo(players), Rewrite::PreventAll) => {
                if !reads(&players) {
                    return Err(Unreplaced::Players);
                }
                mask = mask | ReplacementKind::Damage;
            }
            (Replaced::Tokens { players }, Rewrite::Multiply(n)) if n > 1 => {
                if !reads(&players) {
                    return Err(Unreplaced::Players);
                }
                mask = mask | ReplacementKind::Tokens;
            }
            (Replaced::Tokens { players }, Rewrite::Plus(n)) if n > 0 => {
                if !reads(&players) {
                    return Err(Unreplaced::Players);
                }
                mask = mask | ReplacementKind::Tokens;
            }
            (Replaced::Counters { .. }, Rewrite::Multiply(n)) if n > 1 => {
                mask = mask | ReplacementKind::Counters;
            }
            (Replaced::Counters { .. }, Rewrite::Plus(n)) if n > 0 => {
                mask = mask | ReplacementKind::Counters;
            }
            (
                Replaced::None
                | Replaced::ThisEnters
                | Replaced::Draw(..)
                | Replaced::DrawOfAny(_)
                | Replaced::PutInto(..)
                | Replaced::Enters { .. }
                | Replaced::Discarded
                | Replaced::ThisPutInto(_)
                | Replaced::BeginTurn
                | Replaced::Damage
                | Replaced::DamageTo(_)
                | Replaced::Tokens { .. }
                | Replaced::Counters { .. },
                Rewrite::None
                | Rewrite::ToZone(_)
                | Rewrite::ToZoneWithCounter(..)
                | Rewrite::EntersTapped
                | Rewrite::EntersPrepared
                | Rewrite::Sunburst
                | Rewrite::Devour { .. }
                | Rewrite::EntersTappedUnlessFewLands(_)
                | Rewrite::EntersTappedUnlessYouControl(..)
                | Rewrite::EntersTappedUnlessPayLife(_)
                | Rewrite::EntersWithCounters(..)
                | Rewrite::MaySkipTurnToUntap
                | Rewrite::Instead
                | Rewrite::Dredge(_)
                | Rewrite::Choose(..)
                | Rewrite::Multiply(_)
                | Rewrite::Plus(_)
                | Rewrite::Madness
                | Rewrite::PreventAll
                | Rewrite::EntersUnless { .. }
                | Rewrite::EnterAsCopy { .. }
                | Rewrite::RevealAndShuffleIntoLibrary,
            ) => return Err(Unreplaced::Rewrite),
        }
    }
    Ok(mask)
}
