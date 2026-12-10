//! Replacing an installed host that is older than the one the newest installer carries.
//!
//! A library update cannot change the installed host (`vellum_desktop`), so a manifest may offer
//! one: its `host` field names the host's installer serial and interface, and its files of group
//! `host` are the host's files, under `host/<name>/...` for a macOS bundle and `host/<name>` for
//! a Windows or Linux executable. The library decides whether the offer replaces the running host
//! ([`RunningHost::check`]), and once its files are verified in the store, installs them beside
//! the running host to take effect at the next launch ([`RunningHost::install`]). Nothing here
//! asks the player to restart or restarts the app.
//!
//! The running host's serial is the one its seed manifest names: the installer of serial N packs
//! the manifest of serial N beside the host. A Windows or Linux replacement changes only the
//! executable, not the seed beside it, so a successful install also writes `update/host.json`
//! ([`MARKER`]) with the serial and the SHA-256 of the executable it installed. The marker counts
//! only while the executable still has that hash, so reinstalling an older installer by hand goes
//! back to the seed's serial.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::confined;
use crate::manifest::{self, File, HostRelease};
use crate::paths::{Layout, MANIFEST};

mod install;
#[cfg(test)]
mod tests;

/// The record of the last host this library installed, in the update folder.
pub const MARKER: &str = "host.json";

/// The group of the files that make up a host.
pub const GROUP: &str = "host";

/// The kind of installed host each platform has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A macOS `.app` bundle, replaced as a whole.
    MacBundle,
    /// A Windows executable, which can be renamed but not overwritten while it runs.
    WindowsExe,
    /// A Linux executable, which a rename can replace while it runs.
    LinuxExe,
}

impl Kind {
    /// The kind of host a platform name ([`crate::verify::platform`]) has.
    #[must_use]
    pub fn of_platform(platform: &str) -> Option<Kind> {
        match platform.split('-').next()? {
            "macos" => Some(Kind::MacBundle),
            "windows" => Some(Kind::WindowsExe),
            "linux" => Some(Kind::LinuxExe),
            _ => None,
        }
    }
}

/// Why an offered host does not replace the running one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The offered serial is not higher than the running host's.
    NotNewer,
    /// The offered host's interface major differs from this library's.
    OtherMajor,
    /// macOS runs the app from a randomized read-only copy (App Translocation), so the bundle the
    /// player installed cannot be found from here.
    Translocated,
    /// The folder holding the host cannot be written, as on a read-only volume or in a folder
    /// only an administrator may change.
    NotWritable(String),
    /// The manifest's host files do not describe one host of this platform's kind.
    Malformed(String),
}

/// One host file and where it goes: `rest` is its path inside a bundle, empty for an
/// executable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned<'a> {
    /// The path inside the bundle, or empty for a Windows or Linux executable.
    pub rest: PathBuf,
    /// The signed manifest's entry for it.
    pub file: &'a File,
}

/// What `update/host.json` records of the last host this library installed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Marker {
    /// The installer serial of the installed host.
    serial: u64,
    /// The SHA-256 of the executable the install put where the running one is.
    sha256: String,
    /// The process that installed it. A library loaded again into that process (a library swap)
    /// treats the replacement as done, since its host is the one the install moved aside.
    pid: u32,
}

/// The installed host this process runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningHost {
    /// The platform's kind of host.
    pub kind: Kind,
    /// What a replacement replaces: the `.app` bundle on macOS, the executable elsewhere.
    pub path: PathBuf,
    /// The running executable.
    pub exe: PathBuf,
    /// The serial the seed manifest beside the host names.
    pub seed_serial: u64,
}

impl RunningHost {
    /// The host of this process on `platform`, found from `std::env::current_exe` (the host and
    /// the library share the process). `None` for a platform with no installed host, or a host
    /// with no seed manifest beside it, such as a development build.
    #[must_use]
    pub fn current(platform: &str) -> Option<RunningHost> {
        RunningHost::locate(&std::env::current_exe().ok()?, Kind::of_platform(platform)?)
    }

    /// The host whose executable is `exe`: on macOS the bundle around
    /// `<name>.app/Contents/MacOS/<exe>` with its seed in `Contents/Resources/seed/`, elsewhere
    /// the executable with `seed/` beside it. `None` when `exe` is not laid out that way or the
    /// seed's manifest cannot be read.
    #[must_use]
    pub fn locate(exe: &Path, kind: Kind) -> Option<RunningHost> {
        let beside = exe.parent()?;
        let (path, seed) = match kind {
            Kind::MacBundle => {
                let contents = beside.parent()?;
                let bundle = contents.parent()?;
                let laid_out = beside.file_name()? == "MacOS"
                    && contents.file_name()? == "Contents"
                    && bundle.extension()? == "app";
                if !laid_out {
                    return None;
                }
                (
                    bundle.to_path_buf(),
                    contents.join("Resources").join("seed"),
                )
            }
            Kind::WindowsExe | Kind::LinuxExe => (exe.to_path_buf(), beside.join("seed")),
        };
        let bytes = fs::read(seed.join(MANIFEST)).ok()?;
        let seed_serial = manifest::parse(&bytes).ok()?.serial;
        Some(RunningHost {
            kind,
            path,
            exe: exe.to_path_buf(),
            seed_serial,
        })
    }

    /// The folder holding the host, where a replacement is assembled and renamed.
    fn parent(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("."))
    }

    /// `<host name><suffix>`, a sibling of the host, such as `Vellum.app.old`.
    fn sibling(&self, suffix: &str) -> PathBuf {
        let mut name = self
            .path
            .file_name()
            .map(OsString::from)
            .unwrap_or_default();
        name.push(suffix);
        self.parent().join(name)
    }

    /// The installer serial of the running host: the seed's, or the one `update/host.json`
    /// records when that install is this executable. Hashes the executable when the marker
    /// names a higher serial, so a caller reads it once per run.
    #[must_use]
    pub fn serial(&self, layout: &Layout) -> u64 {
        let Some(marker) = read_marker(layout) else {
            return self.seed_serial;
        };
        if marker.serial <= self.seed_serial {
            return self.seed_serial;
        }
        let installed = marker.pid == std::process::id()
            || hash_file(&self.exe).is_ok_and(|sha256| sha256 == marker.sha256);
        if installed {
            marker.serial
        } else {
            self.seed_serial
        }
    }

    /// Whether `release` should replace this host, whose installer serial is `serial`: its
    /// serial is higher, its interface major is `interface_major`, and the folder holding the
    /// host can be written. On macOS a translocated bundle is never replaced.
    ///
    /// # Errors
    ///
    /// The first rule the offer or this install breaks.
    pub fn check(
        &self,
        release: &HostRelease,
        interface_major: u32,
        serial: u64,
    ) -> Result<(), Refusal> {
        if release.interface[0] != interface_major {
            return Err(Refusal::OtherMajor);
        }
        if release.serial <= serial {
            return Err(Refusal::NotNewer);
        }
        if self.kind == Kind::MacBundle
            && self.path.to_string_lossy().contains("/AppTranslocation/")
        {
            return Err(Refusal::Translocated);
        }
        let parent = self.parent();
        let (probe, file) = confined::create_temp_file(parent, ".vellum-host-probe")
            .map_err(|error| Refusal::NotWritable(format!("{}: {error}", parent.display())))?;
        drop(file);
        let _ = fs::remove_file(probe);
        Ok(())
    }

    /// Where each of the manifest's host files goes. Every path is `host/<name>/<rest>` for a
    /// bundle, all with one `<name>`, or a single `host/<name>` for an executable; the running
    /// host's own name replaces `<name>`, so a renamed install still gets its files.
    ///
    /// # Errors
    ///
    /// When there are no host files or they do not have that shape.
    pub fn plan<'a>(&self, files: &'a [File]) -> Result<Vec<Planned<'a>>, Refusal> {
        let malformed = |why: String| Err(Refusal::Malformed(why));
        let mut name = None;
        let mut planned = Vec::new();
        for file in files.iter().filter(|file| file.group == GROUP) {
            let mut parts = Path::new(&file.path).components();
            let (Some(Component::Normal(top)), Some(Component::Normal(first))) =
                (parts.next(), parts.next())
            else {
                return malformed(format!("host file {:?} is not under host/", file.path));
            };
            if top != "host" || name.get_or_insert(first) != &first {
                return malformed(format!("host file {:?} is outside the host", file.path));
            }
            let rest = parts.as_path().to_path_buf();
            if rest
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
            {
                return malformed(format!("host file {:?} has an unusual path", file.path));
            }
            planned.push(Planned { rest, file });
        }
        let shaped = match self.kind {
            Kind::MacBundle => planned.iter().all(|file| !file.rest.as_os_str().is_empty()),
            Kind::WindowsExe | Kind::LinuxExe => {
                planned.len() == 1 && planned[0].rest.as_os_str().is_empty()
            }
        };
        if planned.is_empty() || !shaped {
            return malformed(format!("{} host files do not make one host", planned.len()));
        }
        Ok(planned)
    }

    /// Installs the host files of `planned`, which are in `layout`'s store, so that the next
    /// launch runs them, and records `release` in `update/host.json`. `codesign` checks an
    /// assembled macOS bundle ([`codesign_verify`] in a build). Any failure leaves the running
    /// host where it was.
    ///
    /// # Errors
    ///
    /// When a stored file no longer matches the manifest, a file cannot be written, the bundle
    /// fails `codesign`, or a rename fails.
    pub fn install(
        &self,
        layout: &Layout,
        release: &HostRelease,
        planned: &[Planned<'_>],
        codesign: &dyn Fn(&Path) -> io::Result<()>,
    ) -> io::Result<()> {
        let sources: Vec<_> = planned
            .iter()
            .map(|planned| (planned, layout.stored(&planned.file.sha256)))
            .collect();
        match self.kind {
            Kind::MacBundle => install::bundle(self, &sources, codesign)?,
            Kind::WindowsExe => install::windows(self, &sources[0].1, sources[0].0.file)?,
            Kind::LinuxExe => install::linux(self, &sources[0].1, sources[0].0.file)?,
        }
        // The executable the next launch runs, so `serial` can tell the install still stands.
        let exe_rest = self.exe.strip_prefix(&self.path).unwrap_or(Path::new(""));
        if let Some(planned) = planned.iter().find(|planned| planned.rest == exe_rest) {
            let marker = Marker {
                serial: release.serial,
                sha256: planned.file.sha256.clone(),
                pid: std::process::id(),
            };
            let bytes = serde_json::to_vec(&marker).map_err(io::Error::other)?;
            layout.write_atomic_confined(Path::new(MARKER), &bytes)?;
        }
        Ok(())
    }

    /// Deletes what an install in an earlier run left beside the host: the `.old` host it moved
    /// aside, and a `.new` one it did not finish. Skipped in the process that installed, whose
    /// running host is the `.old` one.
    pub fn remove_leftovers(&self, layout: &Layout) {
        if read_marker(layout).is_some_and(|marker| marker.pid == std::process::id()) {
            return;
        }
        for suffix in [".old", ".new"] {
            let path = self.sibling(suffix);
            if let Err(error) = install::remove(self.kind, &path) {
                eprintln!("updater: could not delete {}: {error}", path.display());
            }
        }
    }
}

/// Checks a bundle's signature with `/usr/bin/codesign --verify --deep --strict`.
///
/// # Errors
///
/// When `codesign` cannot run or reports a problem.
pub fn codesign_verify(bundle: &Path) -> io::Result<()> {
    let output = std::process::Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(bundle)
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "codesign rejected {}: {}",
            bundle.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

fn read_marker(layout: &Layout) -> Option<Marker> {
    let bytes = layout.read_confined(Path::new(MARKER)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The SHA-256 of the file at `path`, read without following a symbolic link.
fn hash_file(path: &Path) -> io::Result<String> {
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    confined::apply_no_follow(&mut opts);
    let mut file = opts.open(path)?;
    confined::check_opened_regular(&file, path)?;
    Ok(crate::verify::hash_open(&mut file)?.1)
}
