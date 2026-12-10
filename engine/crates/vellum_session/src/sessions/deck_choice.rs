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
    start_table(deck, opponent_deck, 1, opponent, seed)
}

/// Builds the [`StartGame`] as [`start_match`] does, for a table of the human in seat 0 and
/// `opponents` AI seats after them, each playing `opponent_deck` (or the mirror) with the
/// agent `opponent`. A shared deck seats two, so it takes one opponent.
///
/// # Errors
///
/// As [`start_match`], and when the format does not seat that many players.
pub fn start_table(
    deck: &str,
    opponent_deck: Option<&str>,
    opponents: u8,
    opponent: &str,
    seed: u64,
) -> Result<StartGame, SessionError> {
    let deck = chosen_deck(deck, seed)?;
    if deck.commander.is_some() {
        return Err(SessionError::Deck {
            reason: Msg::error_cause("a Commander deck plays only a Commander game".to_owned()),
        });
    }
    let owned = |list: &vellum_engine::Decklist| {
        list.iter()
            .map(|&(count, name)| (count, name.to_owned()))
            .collect::<Vec<_>>()
    };
    let list = owned(deck.list);
    let sideboard = owned(deck.sideboard);
    let seats = 1 + usize::from(opponents);
    let format = if deck.shared {
        Format::SHARED_DECK
    } else {
        Format::CONSTRUCTED
    };
    if !format.seats().contains(seats) {
        return Err(SessionError::Deck {
            reason: Msg::error_cause(format!("this format does not seat {seats} players")),
        });
    }
    let (format, decks, sideboards) = if deck.shared {
        (
            Format::SHARED_DECK,
            vec![list, Vec::new()],
            vec![sideboard.clone(), sideboard],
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
            std::iter::once(list)
                .chain(std::iter::repeat_n(owned(theirs.list), seats - 1))
                .collect(),
            std::iter::once(sideboard)
                .chain(std::iter::repeat_n(owned(theirs.sideboard), seats - 1))
                .collect::<Vec<_>>(),
        )
    };
    let seats = u8::try_from(seats).expect("the format seats at most six");
    Ok(StartGame {
        seed,
        format,
        decks,
        human: Some(Seat::P0),
        agents: StartGame::others(seats, Some(Seat::P0), opponent),
        stops: StopsSetting::SMART,
        sideboards,
    })
}

/// Builds the [`StartGame`] of a Commander game: the human in seat 0 playing `deck` (a key of a
/// `vellum_protocol::DECKS` entry whose format is Commander) and `opponents` AI seats after
/// them, playing the other Commander decks in the order `DECKS` lists them, starting over
/// when there are more opponents than other decks. Each seat's commander is its one-card
/// sideboard, which `ReplayFile::setup` seats in the command zone (a Commander game has no
/// sideboard, CR 903.5f).
///
/// # Errors
///
/// When `deck` is no Commander deck, or the format does not seat `opponents` + 1 players.
pub fn start_commander(
    deck: &str,
    opponents: u8,
    opponent: &str,
    seed: u64,
) -> Result<StartGame, SessionError> {
    let commander_decks: Vec<&'static str> = (vellum_protocol::DECKS.iter())
        .filter(|choice| choice.format == Some(vellum_protocol::COMMANDER_FORMAT))
        .map(|choice| choice.key)
        .collect();
    if !commander_decks.contains(&deck) {
        return Err(unknown_deck(deck, false));
    }
    let seats = 1 + usize::from(opponents);
    if !Format::COMMANDER.seats().contains(seats) {
        return Err(SessionError::Deck {
            reason: Msg::error_cause(format!("this format does not seat {seats} players")),
        });
    }
    let others: Vec<&str> = commander_decks
        .iter()
        .copied()
        .filter(|&key| key != deck)
        .collect();
    let keys: Vec<&str> = std::iter::once(deck)
        .chain((0..seats - 1).map(|at| others[at % others.len()]))
        .collect();
    let (mut decks, mut commanders) = (Vec::new(), Vec::new());
    for key in keys {
        let named = decks::named(key).ok_or_else(|| unknown_deck(key, false))?;
        let commander = named.commander.ok_or_else(|| unknown_deck(key, false))?;
        decks.push(
            named
                .list
                .iter()
                .map(|&(count, name)| (count, name.to_owned()))
                .collect(),
        );
        commanders.push(vec![(1, commander.to_owned())]);
    }
    let seats = u8::try_from(seats).expect("the format seats at most six");
    Ok(StartGame {
        seed,
        format: Format::COMMANDER,
        decks,
        human: Some(Seat::P0),
        agents: StartGame::others(seats, Some(Seat::P0), opponent),
        stops: StopsSetting::SMART,
        sideboards: commanders,
    })
}

/// What `seed` is mixed with to pick the opponent's random deck.
const OPPONENT_STREAM: u64 = 0x9E37_79B9_7F4A_7C15;

/// The deck `key` names: a deck of `vellum_protocol::DECKS`, or for
/// `vellum_protocol::RANDOM_DECK` one of its constructed decks, picked from `seed`.
fn chosen_deck(key: &str, seed: u64) -> Result<decks::NamedDeck, SessionError> {
    let key = if key == vellum_protocol::RANDOM_DECK {
        let constructed: Vec<&str> = (vellum_protocol::DECKS.iter())
            .filter(|choice| !choice.shared && choice.format.is_none())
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
