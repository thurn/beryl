//! Starting a new game from a checkpoint, as the ladder's start positions and the champion
//! benchmark's corpus do: a game of a seed arranged as the board stood just before a turn
//! began, so the turn begins again (untap, upkeep and draw) as it did.

use vellum_engine::{GameTable, Layout, Profile, State};

use super::Checkpoint;

/// Whether a game can start from `board`: nothing lasts past the turn's beginning off the
/// board, which a checkpoint does not record ([`Checkpoint::lingering`]).
pub fn clean(board: &Checkpoint) -> bool {
    board.lingering.is_none()
}

/// The state a new game of `seed` starts from at `board`, before its turn begins, under the
/// smart stops. The library cards no player knows are shuffled by `seed`; a library card some
/// player knows stays where it was, known to them ([`Checkpoint::arrange`]).
///
/// # Errors
///
/// When the table's decks cannot hold the board, or `L` cannot.
pub fn start<L: Layout>(t: &GameTable, board: &Checkpoint, seed: u64) -> Result<State<L>, String> {
    let mut s = State::<L>::deal(t, seed, Profile::SMART).map_err(|e| e.to_string())?;
    board
        .arrange(t, &mut s, seed)
        .map_err(|e| format!("a position of turn {}: {e}", board.turn))?;
    Ok(s)
}
