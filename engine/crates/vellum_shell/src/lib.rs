//! What both app shells share, the Tauri app (`vellum_app`) and the client (`vellum_client`), so that
//! they keep one set of data: the profile an instance runs as ([`Profile`]), the folders it
//! keeps its data, logs and bug reports in ([`Dirs`]), the game sessions that save replays and
//! the games ledger there ([`sessions`]), resuming the newest unfinished game
//! ([`resume_latest`]), finding and zipping a saved bug report ([`reports`]), and removing the
//! player's paths and names from any text before it leaves the machine ([`Scrubber`]). A game saved
//! by either app resumes in the other. Nothing here names a Tauri or windowing type.

mod dirs;
mod instance;
mod profile;
pub mod reports;
mod scrub;

pub use dirs::{Dirs, desktop_base, desktop_logs};
pub use instance::{InstanceLock, Taken};
pub use profile::{InvalidName, Profile};
pub use scrub::Scrubber;

use vellum_engine::CardTable;
use vellum_session::{GameUpdate, Resumed, Sessions};

/// The sessions, playing with `cards`, writing replays into `<data>/replays` and the games ledger into
/// `<data>/games.jsonl`, and handing every update to `emit`.
pub fn sessions(
    cards: &'static CardTable,
    dirs: &Dirs,
    emit: impl Fn(GameUpdate) + Send + Sync + 'static,
) -> Sessions {
    Sessions::new(cards, Some(dirs.data.join("replays")), emit)
        .with_ledger(dirs.data.join("games.jsonl"))
}

/// Resumes the newest unfinished game saved in the sessions' replay folder, if there is one
/// and no game is being played, and says which session it is and how many saved games that
/// could not be restored were moved aside on the way ([`Sessions::resume_latest`]). While a
/// game is being played, returns that game's session.
pub fn resume_latest(sessions: &Sessions) -> Resumed {
    sessions.resume_latest()
}
