//! Handles the child process started by the library's native crash reporter.

use std::ffi::CString;
use std::path::{Path, PathBuf};

use vellum_update::Layout;

use crate::ffi::{Api, VELLUM_STATUS_FAILED};
use crate::library::{SeedAnchor, Source, Validator, seed_anchor};

/// The first argument of a crash-monitor invocation. Installed libraries start the host with it.
const FLAG: &str = "--crash-monitor";

/// The arguments after [`FLAG`]: the socket, the data folder and the running version folder.
fn monitor_arguments(
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<(std::ffi::OsString, PathBuf, PathBuf), String> {
    let socket = args.next().ok_or("the crash monitor needs a socket")?;
    let base = PathBuf::from(
        args.next()
            .ok_or("the crash monitor needs the data folder")?,
    );
    let version = PathBuf::from(
        args.next()
            .ok_or("the crash monitor needs the version folder")?,
    );
    Ok((socket, base, version))
}

/// The monitor invocation supplies the socket, installation base and running version folder.
/// This path never starts a client or records a launch in the guard.
pub fn run_if_requested() -> Option<Result<(), String>> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != FLAG {
        return None;
    }
    Some((|| {
        let (socket, base, version) = monitor_arguments(args)?;
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        let layout = Layout::new(&base);
        let anchor = seed_anchor(&executable);
        let source = source(&layout, anchor, &version)?;
        let validator = Validator::production(layout);
        let library = validator.validate(&source)?;
        let api = Api::load(&library)?;
        let serve = api
            .vellum_crash_monitor
            .ok_or("the library has no crash monitor")?;
        let socket = CString::new(socket.to_str().ok_or("the monitor socket is not UTF-8")?)
            .map_err(|error| error.to_string())?;
        // SAFETY: the socket is a NUL-terminated UTF-8 string that outlives the call.
        #[expect(unsafe_code, reason = "runs the library's exported crash monitor")]
        let status = unsafe { serve(socket.as_ptr()) };
        if status == VELLUM_STATUS_FAILED {
            return Err("the crash monitor failed".into());
        }
        Ok(())
    })())
}

pub(crate) fn source(
    layout: &Layout,
    anchor: SeedAnchor,
    version: &Path,
) -> Result<Source, String> {
    // The child never loads a library by an arbitrary path from its command line. The path
    // identifies either the seed or a commit that still has to pass the normal validation.
    if std::fs::canonicalize(&anchor.version_dir).is_ok_and(|seed| seed == version) {
        return Ok(Source::Seed(anchor));
    }
    let versions = std::fs::canonicalize(layout.versions()).map_err(|error| error.to_string())?;
    let commit = version
        .strip_prefix(versions)
        .ok()
        .filter(|path| path.components().count() == 1)
        .and_then(Path::to_str)
        .ok_or("the crash monitor's version is outside the installation")?;
    Ok(Source::Version(commit.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Installed libraries start the host as `--crash-monitor <socket> <base> <version>`, and
    /// installed hosts parse exactly that. A change to it needs a new installer for every
    /// tester, because a library update cannot change an installed host.
    #[test]
    fn the_crash_monitor_arguments_are_frozen() {
        assert_eq!(FLAG, "--crash-monitor");
        let args = ["sock", "base", "version"].map(std::ffi::OsString::from);
        let (socket, base, version) = monitor_arguments(args.into_iter()).unwrap();
        assert_eq!(socket, "sock");
        assert_eq!(base, PathBuf::from("base"));
        assert_eq!(version, PathBuf::from("version"));
        assert!(
            monitor_arguments(["sock", "base"].map(std::ffi::OsString::from).into_iter()).is_err()
        );
    }

    #[test]
    fn the_child_identifies_the_seed_or_installed_version() {
        let scratch = crate::support::Scratch::new("monitor-version");
        let layout = Layout::new(scratch.path());
        let anchor = SeedAnchor {
            library_dir: scratch.path().join("libraries"),
            version_dir: scratch.path().join("seed"),
        };
        let version = layout.version("abcdef");
        for dir in [&version, &anchor.version_dir] {
            std::fs::create_dir_all(dir).unwrap();
        }
        assert_eq!(
            source(
                &layout,
                anchor.clone(),
                &anchor.version_dir.canonicalize().unwrap()
            )
            .unwrap(),
            Source::Seed(anchor.clone()),
        );
        assert_eq!(
            source(&layout, anchor.clone(), &version.canonicalize().unwrap()).unwrap(),
            Source::Version("abcdef".to_owned()),
        );
        assert!(source(&layout, anchor, scratch.path()).is_err());
    }
}
