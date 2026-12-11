//! Handles the child process a library starts to learn whether a downloaded version resumes the
//! game in progress exactly as it was played, before it asks the host to swap to that version
//! in the middle of the game.

use std::ffi::{CString, OsString};
use std::path::{Path, PathBuf};

use vellum_update::Layout;

use crate::crash_monitor;
use crate::ffi::{Api, VELLUM_STATUS_FAILED};
use crate::library::{Validator, seed_anchor};

/// The first argument of a resume check. Libraries start the host with it.
const FLAG: &str = "--check-resume";

/// The arguments after [`FLAG`]: the copy of the save to check, the data folder and the
/// folder of the version to check it with.
fn check_arguments(
    mut args: impl Iterator<Item = OsString>,
) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let mut next = |what: &str| {
        args.next()
            .map(PathBuf::from)
            .ok_or_else(|| format!("the resume check needs {what}"))
    };
    Ok((
        next("a saved game")?,
        next("the data folder")?,
        next("the version folder")?,
    ))
}

/// Runs the resume check when the host was started for one: `Some(Ok)` when the version
/// resumes the save as it was played. Like the crash monitor, it never starts a client or
/// records a launch in the guard, and the version passes the same validation as any version
/// the host loads.
pub fn run_if_requested() -> Option<Result<(), String>> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != FLAG {
        return None;
    }
    Some(check_arguments(args).and_then(|(save, base, version)| check(&save, &base, &version)))
}

fn check(save: &Path, base: &Path, version: &Path) -> Result<(), String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let layout = Layout::new(base);
    let version = std::fs::canonicalize(version).map_err(|error| error.to_string())?;
    let source = crash_monitor::source(&layout, seed_anchor(&executable), &version)?;
    let validator = Validator::production(layout);
    let library = validator.validate(&source)?;
    let api = Api::load(&library)?;
    let check = api
        .vellum_check_resume
        .ok_or("the library has no resume check")?;
    let text = |path: &Path| {
        CString::new(path.to_str().ok_or("a path is not UTF-8")?).map_err(|error| error.to_string())
    };
    let (save, version) = (text(save)?, text(&version)?);
    // SAFETY: both are NUL-terminated UTF-8 strings that outlive the call.
    #[expect(unsafe_code, reason = "runs the library's exported resume check")]
    let status = unsafe { check(save.as_ptr(), version.as_ptr()) };
    if status == VELLUM_STATUS_FAILED {
        Err("the version does not resume the game as it was played".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Libraries start the host as `--check-resume <save> <base> <version>`, and installed
    /// hosts parse exactly that. A change to it needs a new installer for every tester,
    /// because a library update cannot change an installed host.
    #[test]
    fn the_check_arguments_are_frozen() {
        assert_eq!(FLAG, "--check-resume");
        let args = ["save", "base", "version"].map(OsString::from);
        let (save, base, version) = check_arguments(args.into_iter()).unwrap();
        assert_eq!(save, PathBuf::from("save"));
        assert_eq!(base, PathBuf::from("base"));
        assert_eq!(version, PathBuf::from("version"));
        assert!(check_arguments(["save", "base"].map(OsString::from).into_iter()).is_err());
    }
}
