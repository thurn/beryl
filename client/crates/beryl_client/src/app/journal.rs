//! Starts the journal for a game the player plays: the panic hook that writes every panic to
//! it, and the file it is written to in the player's logs folder.

use beryl_shell::Dirs;

use crate::options::Options;

/// Makes `dirs` the process's folders, which opens the journal file in `dirs.logs`. Only a game
/// the player plays calls this, so that `--agent` and replay runs never write into the player's
/// folders.
pub fn open_player_dirs(dirs: &Dirs) {
    dirs.open();
}

/// The folders a run of `options` keeps its data in: the ones `find` gives for a game the
/// player plays, and none for a game an agent plays or a resumed replay or table.
pub fn folders_for(options: &Options, find: impl FnOnce() -> Option<Dirs>) -> Option<Dirs> {
    if options.agent.is_some() || options.replay.is_some() || options.table.is_some() {
        return None;
    }
    find()
}
