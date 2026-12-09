//! The compiler wrapper and the test runner.
//!
//! - `ignite rustc-wrap`, set as Cargo's `RUSTC_WRAPPER`, runs the compiler and appends one
//!   JSON line per compile unit to the build's units file: crate, mode, instructions, CPU
//!   seconds, whether the unit was rebuilt, and when it started and ended.
//! - `ignite runner`, set as Cargo's target runner, does the same for each test process.
//!
//! Cargo runs `RUSTC_WRAPPER` and the runner as one program path with no arguments of its own,
//! so [`write_shims`] puts a copy of the `ignite` executable under each verb's name into a shim
//! directory, and [`cargo_env`] points Cargo at them. The executable picks its verb from the
//! name it was started by (`ignite_cli`'s `main`). Each shim is a hard link to the executable,
//! or a copy where the two are on different file systems.
//!
//! The shims were shell scripts on macOS and Linux, and batch files on Windows. Both lost
//! compiles: `cmd.exe` refuses a command line over 8191 characters, which the compile of a crate
//! such as `windows-sys` exceeds, and Debian's `/bin/sh` (dash) drops every environment variable
//! whose name is not a valid shell name, such as the `CARGO_BIN_EXE_client-render` that Cargo
//! sets for an integration test of a package with a `client-render` binary, so that test's
//! `env!` failed to compile. An executable passes its environment on untouched.
//!
//! The shim directory holds no `cargo` and never goes on a session's `PATH`. A `cargo` that
//! sent each call through `ignite run` would break the cargo calls agents and recipes make: the
//! daemon runs the command with its own environment (so `RUSTFLAGS` and the like are lost), no
//! standard input, and a reply that holds only the end of the output and Ignite's exit code, or
//! a handle once the call outlives the client's wait.

use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use ignite_core::protocol::hub::CompileUnit;
use ignite_core::time::{SystemClock, Timestamp};
use ignite_core::traits::Clock;
use ignite_os::Native;
use ignite_os::usage::{ProcessUsage, UsageReader};
use serde::Serialize;

/// The variable that names the build's units file. The wrapper and the runner record nothing
/// when it is unset.
pub const UNITS_ENV: &str = "IGNITE_UNITS";

/// Files that earlier releases wrote into a shim directory: a `cargo` shim that is gone, and
/// Windows' batch shims. [`write_shims`] deletes them, so no `cargo` is left in a shim directory
/// to divert a call. The shell-script shims of macOS and Linux had the names the shims still
/// have, so [`write_shims`] replaces them.
const RETIRED: [&str; 5] = [
    ".ignite-shims",
    "cargo",
    "cargo.cmd",
    // The batch shims that Windows releases wrote before the shims became executables.
    "rustc-wrap.cmd",
    "test-runner.cmd",
];

/// The compiler wrapper's name in a shim directory.
#[cfg(unix)]
pub const RUSTC_WRAP_SHIM: &str = "rustc-wrap";
/// The test runner's name in a shim directory.
#[cfg(unix)]
pub const RUNNER_SHIM: &str = "test-runner";
/// The compiler wrapper's name in a shim directory.
#[cfg(windows)]
pub const RUSTC_WRAP_SHIM: &str = "rustc-wrap.exe";
/// The test runner's name in a shim directory.
#[cfg(windows)]
pub const RUNNER_SHIM: &str = "test-runner.exe";

/// The mode recorded for a test process run by `ignite runner`.
pub const RUN_MODE: &str = "run";

/// Puts the compiler wrapper and the test runner into `dir`, each the `ignite` executable at
/// `ignite` under the name of its verb. A shim that already is that executable is left alone,
/// and one that is not, such as the shell script of an earlier release, is replaced whole, so
/// this is safe while builds run the shims.
pub fn write_shims(dir: &Path, ignite: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    for name in RETIRED {
        match fs::remove_file(dir.join(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    for name in [RUSTC_WRAP_SHIM, RUNNER_SHIM] {
        install(dir, name, ignite)?;
    }
    Ok(())
}

static NEXT_PARTIAL: AtomicU64 = AtomicU64::new(0);

fn partial_path(dir: &Path, name: &str) -> PathBuf {
    let seq = NEXT_PARTIAL.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("{name}.{}.{seq}.partial", std::process::id()))
}

/// Makes `dir/name` a hard link to `ignite`, or a copy where a link is impossible. A link keeps
/// the release's file alive after the updater deletes its directory, so a shim never names a
/// missing executable. The new file is made beside the shim and renamed over it, so a build that
/// starts the shim meanwhile runs either the old file or the new one, never a part.
fn install(dir: &Path, name: &str, ignite: &Path) -> io::Result<()> {
    let path = dir.join(name);
    if same_file(&path, ignite) {
        return Ok(());
    }
    let partial = partial_path(dir, name);
    let _ = fs::remove_file(&partial);
    if fs::hard_link(ignite, &partial).is_err() {
        let copied = fs::copy(ignite, &partial).and_then(|_| keep_modified(ignite, &partial));
        if let Err(error) = copied {
            let _ = fs::remove_file(&partial);
            return Err(error);
        }
    }
    if let Err(error) = fs::rename(&partial, &path) {
        let _ = fs::remove_file(&partial);
        // Windows will not replace a running executable. The shim that is running is a
        // complete older release, which does the same work, so keep it.
        if !path.exists() {
            return Err(error);
        }
    }
    Ok(())
}

/// Gives the copy `to` the modification time of `from`, as a hard link has, so that
/// [`same_file`] knows the copy on the next call. Windows copies it already; Unix does not.
fn keep_modified(from: &Path, to: &Path) -> io::Result<()> {
    let modified = fs::metadata(from)?.modified()?;
    fs::File::options()
        .write(true)
        .open(to)?
        .set_modified(modified)
}

/// Whether `a` and `b` have the same size and modification time, as a hard link or a copy made
/// by [`install`] has.
fn same_file(a: &Path, b: &Path) -> bool {
    let (Ok(a), Ok(b)) = (fs::metadata(a), fs::metadata(b)) else {
        return false;
    };
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

/// The variables that make Cargo compile through the wrapper and run tests through the runner
/// in the shim directory `shims`, recording into `units`.
pub fn cargo_env(shims: &Path, units: &Path) -> Vec<(String, String)> {
    vec![
        (
            "RUSTC_WRAPPER".to_owned(),
            shims.join(RUSTC_WRAP_SHIM).display().to_string(),
        ),
        (
            runner_variable(),
            shims.join(RUNNER_SHIM).display().to_string(),
        ),
        (UNITS_ENV.to_owned(), units.display().to_string()),
    ]
}

/// Cargo's runner variable for the host, such as `CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER`.
fn runner_variable() -> String {
    let os = match std::env::consts::OS {
        "macos" => "apple_darwin",
        "linux" => "unknown_linux_gnu",
        "windows" => "pc_windows_msvc",
        other => other,
    };
    format!("CARGO_TARGET_{}_{}_RUNNER", std::env::consts::ARCH, os).to_uppercase()
}

/// The hidden `ignite rustc-wrap <rustc> <args...>` subcommand.
pub fn rustc_wrap(args: &[String]) -> i32 {
    let Some((program, rest)) = args.split_first() else {
        eprintln!("ignite rustc-wrap: no compiler given");
        return 1;
    };
    let unit = CompileArgs::parse(args);
    let rebuilt = unit.as_ref().is_some_and(CompileArgs::built_before);
    let started = SystemClock.now();
    let (code, usage) = match run_measured(program, rest) {
        Ok(ran) => ran,
        Err(error) => {
            eprintln!("ignite rustc-wrap: cannot run {program}: {error}");
            return 1;
        }
    };
    if let Some(unit) = unit {
        let compiled = CompileUnit {
            crate_name: recorded_name(
                &unit.crate_name,
                unit.mode == "test",
                std::env::var("CARGO_PKG_NAME").ok().as_deref(),
            ),
            mode: unit.mode.to_owned(),
            instructions: usage.instructions.map(|n| n as f64),
            cpu_s: usage.cpu_s,
            rebuilt,
        };
        record(&compiled, started, None);
    }
    code
}

/// The hidden `ignite runner <test binary> <args...>` subcommand.
pub fn runner(args: &[String]) -> i32 {
    let Some((program, rest)) = args.split_first() else {
        eprintln!("ignite runner: no test binary given");
        return 1;
    };
    let started = SystemClock.now();
    let (code, usage) = match run_measured(program, rest) {
        Ok(ran) => ran,
        Err(error) => {
            eprintln!("ignite runner: cannot run {program}: {error}");
            return 1;
        }
    };
    let ran = CompileUnit {
        crate_name: recorded_name(
            &test_binary_crate(Path::new(program)),
            true,
            std::env::var("CARGO_PKG_NAME").ok().as_deref(),
        ),
        mode: RUN_MODE.to_owned(),
        instructions: usage.instructions.map(|n| n as f64),
        cpu_s: usage.cpu_s,
        rebuilt: false,
    };
    record(&ran, started, exact_test(rest));
    code
}

/// Runs a program with this process's standard streams, which Cargo reads, and returns its exit
/// code with its use. A program ended by a signal returns 128 plus the signal, as a shell does.
fn run_measured(program: &str, args: &[String]) -> io::Result<(i32, ProcessUsage)> {
    let mut child = Command::new(program).args(args).spawn()?;
    let (status, usage) = Native.reap(&mut child)?;
    Ok((exit_code(status), usage))
}

#[cfg(unix)]
fn exit_code(status: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status
        .code()
        .or_else(|| status.signal().map(|s| 128 + s))
        .unwrap_or(1)
}

/// Every Windows process exits with a code.
#[cfg(windows)]
fn exit_code(status: std::process::ExitStatus) -> i32 {
    status.code().unwrap_or(1)
}

/// One line of a units file: the unit, with when it started and ended in milliseconds since the
/// Unix epoch, so a reader can tell how much of a command's time went to compiling.
#[derive(Serialize)]
struct UnitLine<'a> {
    #[serde(flatten)]
    unit: &'a CompileUnit,
    started_ms: i64,
    ended_ms: i64,
    /// The test a runner process ran, when cargo-nextest named exactly one (`--exact <name>`),
    /// so the daemon can charge the process to that test's check.
    #[serde(skip_serializing_if = "Option::is_none")]
    test: Option<&'a str>,
}

/// The test that a test process was asked to run: the argument after `--exact`, which is how
/// cargo-nextest runs each test in a process of its own.
pub(crate) fn exact_test(args: &[String]) -> Option<&str> {
    let at = args.iter().position(|arg| arg == "--exact")?;
    args.get(at + 1)
        .map(String::as_str)
        .filter(|name| !name.starts_with('-'))
}

/// Appends one unit line, for a unit that started at `started` and ends now, to the file
/// `IGNITE_UNITS` names. A failed write loses the line and never fails the compile.
fn record(unit: &CompileUnit, started: Timestamp, test: Option<&str>) {
    let Some(path) = std::env::var_os(UNITS_ENV) else {
        return;
    };
    let line = UnitLine {
        unit,
        started_ms: started.millis(),
        ended_ms: SystemClock.now().millis(),
        test,
    };
    let Ok(mut line) = serde_json::to_vec(&line) else {
        return;
    };
    line.push(b'\n');
    // One `write` call on a file opened to append, so lines from parallel compilers never
    // interleave.
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(&line);
    }
}

/// What the wrapper learns about a compile unit from the compiler's arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CompileArgs {
    crate_name: String,
    mode: &'static str,
    out_dir: Option<PathBuf>,
    /// The `-C extra-filename` suffix Cargo gives each unit's files, such as `-1a2b3c4d`.
    extra_filename: String,
}

impl CompileArgs {
    /// Reads `args` (the compiler first). `None` for Cargo's probes, which ask the compiler for
    /// its version or its configuration and compile no crate.
    fn parse(args: &[String]) -> Option<Self> {
        let mut crate_name = None;
        let mut out_dir = None;
        let mut extra_filename = String::new();
        let mut emit = String::new();
        let mut test = false;
        let mut iter = args.iter().skip(1);
        while let Some(arg) = iter.next() {
            let mut value = |flag: &str| -> Option<String> {
                if arg == flag {
                    iter.next().cloned()
                } else {
                    arg.strip_prefix(flag)
                        .and_then(|rest| rest.strip_prefix('='))
                        .map(str::to_owned)
                }
            };
            if let Some(name) = value("--crate-name") {
                crate_name = Some(name);
            } else if let Some(dir) = value("--out-dir") {
                out_dir = Some(PathBuf::from(dir));
            } else if let Some(kinds) = value("--emit") {
                emit = kinds;
            } else if arg == "--test" {
                test = true;
            } else if let Some(codegen) = value("-C")
                && let Some(suffix) = codegen.strip_prefix("extra-filename=")
            {
                suffix.clone_into(&mut extra_filename);
            }
        }
        let crate_name = crate_name.filter(|name| name != "___")?;
        // With `cargo clippy`, Cargo runs `RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER rustc ...`, so
        // the compiler this wrapper is given is clippy's driver.
        let clippy = Path::new(&args[0])
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| name.starts_with("clippy-driver"));
        let mode = if clippy {
            "clippy"
        } else if test {
            "test"
        } else if !emit.is_empty() && !emit.split(',').any(|kind| kind.starts_with("link")) {
            "check"
        } else {
            "build"
        };
        Some(Self {
            crate_name,
            mode,
            out_dir,
            extra_filename,
        })
    }

    /// Whether the unit's output directory already holds a file of this unit, such as
    /// `libname-hash.rlib` or `name-hash.d`: then this compile rebuilds it.
    fn built_before(&self) -> bool {
        let Some(dir) = &self.out_dir else {
            return false;
        };
        let stem = format!("{}{}", self.crate_name, self.extra_filename);
        let lib = format!("lib{stem}");
        let Ok(entries) = fs::read_dir(dir) else {
            return false;
        };
        entries.filter_map(Result::ok).any(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            [&stem, &lib].iter().any(|prefix| {
                name.strip_prefix(prefix.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
            })
        })
    }
}

/// The name a unit is recorded under. An integration test binary is named for its target, and
/// many packages name that target `all` (`tests/all/main.rs`), so recording `all` added every
/// package's test binary into one entry, which the `slow-crate` rule then reported as a single
/// crate. A test target is recorded as `package::target` instead. A unit test of a library or
/// binary has the package's own crate name, and every other unit keeps its crate name.
fn recorded_name(crate_name: &str, test: bool, package: Option<&str>) -> String {
    match package {
        Some(package) if test && crate_name != package.replace('-', "_") => {
            format!("{package}::{crate_name}")
        }
        _ => crate_name.to_owned(),
    }
}

/// The crate a Cargo test binary belongs to: its file name without Cargo's `-<hash>` suffix.
fn test_binary_crate(binary: &Path) -> String {
    // The stem, not the whole name: a test binary on Windows ends in `.exe`.
    let name = binary
        .file_stem()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    match name.rsplit_once('-') {
        Some((stem, hash)) if !hash.is_empty() && hash.chars().all(|c| c.is_ascii_hexdigit()) => {
            stem.to_owned()
        }
        _ => name,
    }
}

#[cfg(test)]
mod tests;
