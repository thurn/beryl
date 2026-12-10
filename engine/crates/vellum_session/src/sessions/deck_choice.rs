//! The decks a start request names: a deck of `vellum_protocol::DECKS` for each seat, or a
//! random one picked from the game's seed, built into the [`StartGame`] the session plays.

use vellum_card_names::decks;
use vellum_messages::Msg;

use crate::protocol::StopsSetting;
use crate::{Format, Seat, SessionError, StartGame};

/// Builds the [`StartGame`] for `deck` (a key in `vellum_protocol::DECKS`) against `opponent`,
/// dealt from `seed`. A constructed deck is the mirror; a shared deck is the one library both
/// players draw from (`decks[0]`, with `decks[1]` empty).
///
/// # Errors
///
/// When `deck` is not a known key, naming the valid keys.
pub fn start_game(deck: &str, opponent: &str, seed: u64) -> Result<StartGame, SessionError> {
    start_match(deck, None, opponent, seed)
}

/// Builds the [`StartGame`] for the human's `deck` and the opponent's `opponent_deck`, each a
/// key in `vellum_protocol::DECKS` or `vellum_protocol::RANDOM_DECK`, against `opponent`,
/// dealt from `seed`. A random deck is one of the constructed decks, picked from `seed`, so the
/// same seed plays the same decks. No `opponent_deck` plays the mirror. A shared deck is the
/// one library both players draw from (`decks[0]`, with `decks[1]` empty), and then
/// `opponent_deck` is ignored.
///
/// # Errors
///
/// When a deck is not a known key, or `opponent_deck` names a shared deck, naming the valid
/// keys.
pub fn start_match(
    deck: &str,
    opponent_deck: Option<&str>,
    opponent: &str,
    seed: u64,
) -> Result<StartGame, SessionError> {
    let deck = chosen_deck(deck, seed)?;
    let owned = |list: &vellum_engine::Decklist| {
        list.iter()
            .map(|&(count, name)| (count, name.to_owned()))
            .collect::<Vec<_>>()
    };
    let list = owned(deck.list);
    let sideboard = owned(deck.sideboard);
    let (format, decks, sideboards) = if deck.shared {
        (
            Format::SHARED_DECK,
            [list, Vec::new()],
            [sideboard.clone(), sideboard],
        )
    } else {
        let theirs = match opponent_deck {
            // A different stream of the seed, so that two random decks are not always the same.
            Some(key) => chosen_deck(key, seed ^ OPPONENT_STREAM)?,
            None => deck,
        };
        if theirs.shared {
            return Err(unknown_deck(opponent_deck.unwrap_or_default(), true));
        }
        (
            Format::CONSTRUCTED,
            [list, owned(theirs.list)],
            [sideboard, owned(theirs.sideboard)],
        )
    };
    Ok(StartGame {
        seed,
        format,
        decks,
        human: Seat::P0,
        opponent: opponent.to_owned(),
        stops: StopsSetting::SMART,
        sideboards,
    })
}

/// What `seed` is mixed with to pick the opponent's random deck.
const OPPONENT_STREAM: u64 = 0x9E37_79B9_7F4A_7C15;

/// The deck `key` names: a deck of `vellum_protocol::DECKS`, or for
/// `vellum_protocol::RANDOM_DECK` one of its constructed decks, picked from `seed`.
fn chosen_deck(key: &str, seed: u64) -> Result<decks::NamedDeck, SessionError> {
    let key = if key == vellum_protocol::RANDOM_DECK {
        let constructed: Vec<&str> = (vellum_protocol::DECKS.iter())
            .filter(|choice| !choice.shared)
            .map(|choice| choice.key)
            .collect();
        // A SplitMix64 step, so that neighbouring seeds pick unrelated decks.
        let mut mixed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^= mixed >> 31;
        let at = usize::try_from(mixed % constructed.len() as u64).unwrap_or_default();
        constructed[at]
    } else {
        key
    };
    decks::named(key).ok_or_else(|| unknown_deck(key, false))
}

/// The error for a deck key the session does not know, naming the keys it does, or only the
/// constructed ones when `constructed`.
fn unknown_deck(key: &str, constructed: bool) -> SessionError {
    let keys: Vec<&str> = (vellum_protocol::DECKS.iter())
        .filter(|choice| !(constructed && choice.shared))
        .map(|choice| choice.key)
        .chain([vellum_protocol::RANDOM_DECK])
        .collect();
    SessionError::Deck {
        reason: Msg::error_deck_unknown_deck(format!("{key:?}"), keys.join(", ")),
    }
}
