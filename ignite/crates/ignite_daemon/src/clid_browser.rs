//! Keeps the CLI programs the daemon runs from opening browser windows.
//!
//! A CLI whose saved sign-in stops working may start a new sign-in by itself, even in print
//! mode. The Antigravity CLI (`agy` 1.5) prints a Google sign-in URL, runs `open <url>` (found on
//! `PATH`) and waits 60 seconds for the sign-in before it fails. The daemon runs the program for
//! every turn, every probe and, for `agy`, every usage poll. So while a machine's sign-in was
//! broken, for example during a network outage, new browser tabs kept opening on that machine
//! for hours, one for each of those runs.
//!
//! No worker ever needs a window. Every CLI program the daemon starts therefore gets a folder of
//! stand-in programs at the front of its `PATH`. The `open` and `xdg-open` stand-ins print a
//! refusal and exit with status 1, and `BROWSER` names the `xdg-open` one. A CLI that tries to
//! sign in then fails on its own timeout, and the run ends in a hold that the next passing probe
//! ends. The stand-ins also cover the worker's own shell commands, which inherit the same `PATH`.
//!
//! On Windows the function returns no variables. There, a program usually opens a page through
//! the shell or `rundll32`, which Windows finds in its system folder before it searches `PATH`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The folder in the Ignite home that holds the stand-in programs.
const FOLDER: &str = "no-browser";

/// The programs that open a URL or file in another application: `open` on macOS, `xdg-open` on
/// Linux.
const STAND_INS: [&str; 2] = ["open", "xdg-open"];

/// The script each stand-in runs.
const SCRIPT: &str = "#!/bin/sh\n\
     echo \"ignite: CLI workers never open windows or browser tabs; not opening: $*\" >&2\n\
     exit 1\n";

/// The variables that put the stand-ins at the front of `PATH`, after writing them into the
/// Ignite home `home`. The variables are added to the daemon's own environment for each CLI turn,
/// probe and usage poll. When the stand-ins cannot be written, this warns and returns no
/// variables, so the program runs as it did before rather than not at all.
#[must_use]
pub fn no_browser_env(home: &Path) -> Vec<(String, String)> {
    no_browser_env_with(home, std::env::var_os("PATH").as_deref())
}

/// [`no_browser_env`] with the `PATH` to extend given, for tests.
fn no_browser_env_with(home: &Path, path: Option<&OsStr>) -> Vec<(String, String)> {
    if cfg!(windows) {
        return Vec::new();
    }
    let folder = home.join(FOLDER);
    if let Err(error) = write_stand_ins(&folder) {
        eprintln!(
            "ignite: the stand-ins in {} were not written, so a CLI may open a browser: {error}",
            folder.display()
        );
        return Vec::new();
    }
    let mut entries: Vec<PathBuf> = vec![folder.clone()];
    if let Some(path) = path {
        entries.extend(std::env::split_paths(path).filter(|entry| *entry != folder));
    }
    let Some(joined) = std::env::join_paths(entries)
        .ok()
        .and_then(|joined| joined.into_string().ok())
    else {
        eprintln!(
            "ignite: PATH cannot hold {}; a CLI may open a browser",
            folder.display()
        );
        return Vec::new();
    };
    vec![
        ("PATH".to_owned(), joined),
        (
            "BROWSER".to_owned(),
            folder.join("xdg-open").display().to_string(),
        ),
    ]
}

/// Writes each stand-in into `folder` unless it is there already with the same script.
fn write_stand_ins(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for name in STAND_INS {
        let path = folder.join(name);
        if std::fs::read_to_string(&path).is_ok_and(|text| text == SCRIPT) {
            continue;
        }
        // Written beside the stand-in and renamed over it, so that a CLI starting at the same
        // moment never runs a half-written script.
        let partial = folder.join(format!("{name}.partial.{}", std::process::id()));
        std::fs::write(&partial, SCRIPT)?;
        make_executable(&partial)?;
        std::fs::rename(&partial, &path)?;
    }
    Ok(())
}

#[cfg(unix)]
fn make_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::process::Command;

    use super::*;

    fn home(name: &str) -> PathBuf {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-no-browser-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn open_on_the_path_refuses_and_fails() {
        let home = home("refuses");
        let env = no_browser_env_with(&home, Some(OsStr::new("/usr/bin:/bin")));
        let folder = home.join(FOLDER);
        let path = &env.iter().find(|(name, _)| name == "PATH").unwrap().1;
        assert_eq!(path, &format!("{}:/usr/bin:/bin", folder.display()));
        let browser = &env.iter().find(|(name, _)| name == "BROWSER").unwrap().1;
        assert_eq!(browser, &folder.join("xdg-open").display().to_string());

        // A program that runs `open <url>` from this PATH gets the stand-in, which fails
        // and says why, rather than the system's `open`.
        let output = Command::new("/bin/sh")
            .args(["-c", "open https://accounts.example/sign-in"])
            .env("PATH", path)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("not opening: https://accounts.example/sign-in"),
            "{stderr}"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_second_call_keeps_one_copy_of_the_folder_on_the_path() {
        let home = home("twice");
        let first = no_browser_env_with(&home, Some(OsStr::new("/bin")));
        let path = first[0].1.clone();
        let second = no_browser_env_with(&home, Some(OsStr::new(&path)));
        assert_eq!(second[0].1, path);
        let _ = std::fs::remove_dir_all(&home);
    }
}
