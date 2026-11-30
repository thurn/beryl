//! The owners of the shared command lock that can explain a cleanup wait.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use crate::adopt::HANDLE_VARIABLE;
use crate::build::BuildProgress;
use crate::supervise::{PROGRESS_ENV, Run, SpecFile};
use crate::trees::Trees;

#[derive(Clone)]
pub(crate) struct CommandOwner {
    pub(super) description: String,
    pub(super) progress: Arc<BuildProgress>,
}

impl CommandOwner {
    pub(crate) fn new(description: String, progress: Arc<BuildProgress>) -> Self {
        Self {
            description,
            progress,
        }
    }

    fn supervised(run: &Run, spec: &SpecFile) -> Self {
        let mut description = if spec.env.iter().any(|(name, _)| name == PROGRESS_ENV) {
            "ignite run".to_owned()
        } else {
            "supervised command".to_owned()
        };
        if let Some((_, handle)) = spec.env.iter().find(|(name, _)| name == HANDLE_VARIABLE) {
            description.push(' ');
            description.push_str(handle);
        } else if let Some(name) = run.dir().file_name() {
            description.push(' ');
            description.push_str(&name.to_string_lossy());
        }
        if let Some(program) = spec.args.first().and_then(|arg| Path::new(arg).file_name()) {
            use std::fmt::Write as _;
            let _ = write!(description, " (`{}`)", program.to_string_lossy());
        }
        Self::new(description, Arc::new(BuildProgress::supervised(run, spec)))
    }
}

/// A shared lock held by the daemon until a build has published its result.
pub(crate) struct SharedCommandLock {
    _lock: File,
    _owner: Option<Arc<CommandOwner>>,
}

#[derive(Default)]
pub(super) struct CommandOwners(BTreeMap<PathBuf, Vec<Held>>);

enum Held {
    Build(Weak<CommandOwner>),
    Supervised(Run, CommandOwner),
}

impl Held {
    fn live(&self) -> bool {
        match self {
            Self::Build(owner) => owner.strong_count() != 0,
            Self::Supervised(run, _) => run.is_running(),
        }
    }

    fn owner(&self) -> Option<CommandOwner> {
        match self {
            Self::Build(owner) => Some((*owner.upgrade()?).clone()),
            Self::Supervised(_, owner) => Some(owner.clone()),
        }
    }
}

impl CommandOwners {
    fn remember(&mut self, path: &Path, owner: Held) {
        let owners = self.0.entry(path.to_owned()).or_default();
        owners.retain(Held::live);
        owners.push(owner);
    }
}

impl Trees {
    pub(crate) fn hold_command_lock(
        &self,
        path: &Path,
        lock: File,
        owner: Option<CommandOwner>,
    ) -> SharedCommandLock {
        let owner = owner.map(Arc::new);
        if let Some(owner) = &owner {
            self.lock()
                .build_space
                .commands
                .remember(path, Held::Build(Arc::downgrade(owner)));
        }
        SharedCommandLock {
            _lock: lock,
            _owner: owner,
        }
    }

    pub(crate) fn remember_supervised_command(&self, run: &Run, spec: &SpecFile) {
        let Some(path) = &spec.tree_path else {
            return;
        };
        if !run.holds_tree_lock() {
            return;
        }
        let owner = CommandOwner::supervised(run, spec);
        self.lock()
            .build_space
            .commands
            .remember(path, Held::Supervised(run.clone(), owner));
    }

    pub(super) fn command_owner(&self, path: &Path) -> Option<CommandOwner> {
        let mut locked = self.lock();
        let owners = locked.build_space.commands.0.get_mut(path)?;
        owners.retain(Held::live);
        // Keep reporting the earliest holder until it releases the lock.
        owners.iter().find_map(Held::owner)
    }
}
