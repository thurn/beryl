//! The app's append-only record of completed human games.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::protocol::{LossReason, OutcomeView, PlayerView, Side, Status};
use crate::replay::write_atomic;
use crate::{ReplayFile, journal};

pub(crate) struct Ledger {
    path: PathBuf,
    lock: Mutex<()>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct FinishedGame {
    date: String,
    commit: String,
    agent: String,
    result: String,
    turns: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replay: Option<String>,
}

pub(crate) struct Counts {
    pub(crate) against_agent: usize,
    pub(crate) since_report: usize,
}

impl FinishedGame {
    pub(crate) fn new(path: Option<&Path>, replay: &ReplayFile, view: &PlayerView) -> Option<Self> {
        let Status::Over { outcome } = &view.status else {
            return None;
        };
        let result = match outcome {
            OutcomeView::Win {
                winner: Side::YOU, ..
            } => "win",
            OutcomeView::Win {
                reason: LossReason::Concede,
                ..
            } => "concession",
            OutcomeView::Win { .. } => "loss",
            OutcomeView::Draw => "draw",
            OutcomeView::Stalled { .. } => return None,
        };
        let time = journal::utc(SystemTime::now());
        Some(Self {
            date: time[..10].to_owned(),
            commit: replay.commit.as_deref().unwrap_or("unknown").to_owned(),
            agent: replay.agent().to_owned(),
            result: result.to_owned(),
            turns: view.turn.number,
            replay: path.and_then(replay_key).map(str::to_owned),
        })
    }
}

impl Ledger {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            lock: Mutex::new(()),
        }
    }

    /// Records a result for a session configured without a replay directory.
    pub(crate) fn record_end(&self, game: &FinishedGame) {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(error) = self.append(game) {
            self.write_failed(&error);
        }
    }

    /// Saves a final replay with a pending ledger record already on disk. A failure to stage
    /// the record leaves the previous replay in place. Once the replay is saved, an append
    /// failure leaves the pending record for the next startup.
    pub(crate) fn save_finished(
        &self,
        replay: &Path,
        game: &FinishedGame,
        save_replay: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let pending = replay.with_extension("json.pending");
        write_atomic(&pending, &serde_json::to_vec(game)?)
            .map_err(|error| io::Error::other(format!("{}: {error}", pending.display())))?;
        save_replay()?;
        self.complete(&pending, game);
        Ok(())
    }

    /// Reconciles only staged completions. `finished` returns `None` if the replay could not
    /// be verified, so its pending record stays available for a later run.
    pub(crate) fn recover(&self, dir: &Path, finished: impl Fn(&Path) -> Option<bool>) {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return,
            Err(error) => {
                warn(dir, &error);
                return;
            }
        };
        for entry in entries {
            let pending = match entry {
                Ok(entry) => entry.path(),
                Err(error) => {
                    warn(dir, &error);
                    continue;
                }
            };
            if pending.extension().is_none_or(|ext| ext != "pending") {
                continue;
            }
            let replay = pending.with_extension("");
            if replay.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            match read_pending(&pending, &replay) {
                Ok(game) => match finished(&replay) {
                    Some(true) => self.complete(&pending, &game),
                    Some(false) => Self::retire(&pending),
                    None => {}
                },
                Err(error) => warn(&pending, &error),
            }
        }
    }

    fn complete(&self, pending: &Path, game: &FinishedGame) {
        match self.append(game) {
            Ok(()) => Self::retire(pending),
            Err(error) => self.write_failed(&error),
        }
    }

    fn retire(pending: &Path) {
        if let Err(error) = fs::remove_file(pending) {
            journal::write_failed("ledger", &format!("{}: {error}", pending.display()));
        }
    }

    /// The caller holds the ledger lock across the existence check and append. Even an
    /// existing entry must be synced before retirement: the previous process might have
    /// stopped just after writing it.
    fn append(&self, game: &FinishedGame) -> io::Result<()> {
        fs::create_dir_all(self.directory())?;
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&self.path)?;
        let mut exists = false;
        if let Some(key) = &game.replay {
            for line in BufReader::new(&file).split(b'\n') {
                if serde_json::from_slice::<FinishedGame>(&line?)
                    .is_ok_and(|entry| entry.replay.as_ref() == Some(key))
                {
                    exists = true;
                    break;
                }
            }
        }
        if !exists {
            let mut line = serde_json::to_vec(game)?;
            if file.metadata()?.len() != 0 {
                file.seek(SeekFrom::End(-1))?;
                let mut tail = [0];
                file.read_exact(&mut tail)?;
                // Keep an interrupted write from swallowing the next complete line.
                if tail[0] != b'\n' {
                    line.insert(0, b'\n');
                }
            }
            line.push(b'\n');
            file.write_all(&line)?;
        }
        file.sync_data()?;
        #[cfg(unix)]
        File::open(self.directory())?.sync_all()?;
        Ok(())
    }

    /// Publish the report and advance the local checkpoint under the same lock used to append
    /// games. A failed report leaves the previous checkpoint in place.
    pub(crate) fn publish<T, E>(
        &self,
        agent: Option<&str>,
        publish: impl FnOnce(Option<Counts>) -> Result<T, E>,
    ) -> Result<T, E> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let checkpoint = self.path.with_extension("reported");
        let counts = self.totals(agent).and_then(|(total, against_agent)| {
            let previous = match fs::read_to_string(&checkpoint) {
                Ok(text) => text.trim().parse::<usize>().map_err(io::Error::other)?,
                Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
                Err(error) => return Err(error),
            };
            Ok((
                total,
                Counts {
                    against_agent,
                    since_report: total.saturating_sub(previous),
                },
            ))
        });
        let (total, counts) = match counts {
            Ok(counts) => counts,
            Err(error) => {
                warn(&self.path, &error);
                return publish(None);
            }
        };
        let saved = publish(Some(counts))?;
        if let Err(error) = (|| -> io::Result<()> {
            fs::create_dir_all(self.directory())?;
            let mut temporary = tempfile::NamedTempFile::new_in(self.directory())?;
            writeln!(temporary, "{total}")?;
            temporary.as_file().sync_data()?;
            temporary.persist(checkpoint)?;
            Ok(())
        })() {
            self.write_failed(&error);
        }
        Ok(saved)
    }

    fn totals(&self, agent: Option<&str>) -> io::Result<(usize, usize)> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((0, 0)),
            Err(error) => return Err(error),
        };
        let mut total = 0;
        let mut against_agent = 0;
        for line in BufReader::new(file).split(b'\n') {
            let line = line?;
            if let Ok(game) = serde_json::from_slice::<FinishedGame>(&line) {
                total += 1;
                against_agent += usize::from(agent == Some(game.agent.as_str()));
            }
        }
        Ok((total, against_agent))
    }

    fn directory(&self) -> &Path {
        self.path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
    }

    /// Reports that the ledger or its checkpoint could not be written. The message names the
    /// file, which the error alone does not.
    fn write_failed(&self, error: &dyn std::fmt::Display) {
        journal::write_failed("ledger", &format!("{}: {error}", self.path.display()));
    }
}

fn replay_key(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()
}

fn read_pending(pending: &Path, replay: &Path) -> io::Result<FinishedGame> {
    let game: FinishedGame = serde_json::from_slice(&fs::read(pending)?)?;
    if game
        .replay
        .as_deref()
        .zip(replay_key(replay))
        .is_some_and(|(key, name)| key == name)
    {
        Ok(game)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "completion key does not match its replay",
        ))
    }
}

fn warn(path: &Path, error: &io::Error) {
    journal::warn("ledger", error.to_string(), json!({ "path": path }));
}
