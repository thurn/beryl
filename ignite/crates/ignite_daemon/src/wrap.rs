//! The compiler wrapper and the test runner.
//!
//! - `ignite rustc-wrap`, set as Cargo's `RUSTC_WRAPPER`, runs the compiler and appends one
//!   JSON line per compile unit to the build's units file: crate, mode, instructions, CPU
//!   seconds, whether the unit was rebuilt or replaced an output of another hash, and when it
//!   started and ended.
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
    let before = unit.as_ref().map(CompileArgs::built_before);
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
            rebuilt: before == Some(Before::Rebuilt),
            hash_changed: Some(before == Some(Before::HashChanged)),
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
        hash_changed: None,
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
    /// The kind of file the compile writes, which tells this unit's outputs from those of
    /// another unit of the same crate in the same directory.
    output: Output,
    /// The crate's root source file as Cargo passed it, such as `crates/core/src/lib.rs`.
    source: Option<String>,
}

/// What [`CompileArgs::built_before`] found in a unit's output directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Before {
    /// A file of this very unit (same crate, same hash) was there: this compile rebuilds it.
    Rebuilt,
    /// No file of this unit was there, but an output of the same kind of the same crate, built
    /// from the same root source file under another hash, was. Cargo changed the unit's hash:
    /// its features, profile, flags, dependencies or toolchain changed.
    HashChanged,
    /// Nothing of this crate's was there: the tree had never built it.
    New,
}

/// The kind of file a compile unit writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Output {
    /// `lib<name>-<hash>.rmeta` alone, from `cargo check` or `cargo clippy`.
    Metadata,
    /// `lib<name>-<hash>.rlib`, a library built to link.
    Rlib,
    /// `<name>-<hash>` (`.exe` on Windows), a test binary or a binary.
    Executable,
    /// A procedural macro: `lib<name>-<hash>.dylib` or `.so`, or `<name>-<hash>.dll`.
    ProcMacro,
    /// Any other crate type, such as a `cdylib` or a `staticlib`.
    Other,
}

impl Output {
    /// Whether the outputs of one hash, given as their extensions (`""` for none), include a
    /// file of this kind.
    fn among(self, extensions: &[&str]) -> bool {
        let has = |ext: &str| extensions.contains(&ext);
        match self {
            Self::Metadata => has("rmeta") && !has("rlib"),
            Self::Rlib => has("rlib"),
            Self::Executable => has("") || has("exe"),
            Self::ProcMacro => has("dylib") || has("so") || has("dll"),
            Self::Other => extensions.iter().any(|ext| *ext != "d"),
        }
    }
}

/// The extensions of the files Cargo leaves for a unit in its output directory. Other files
/// there, such as `<name>-<hash>.<codegen unit>.rcgu.o`, are left out.
const UNIT_EXTENSIONS: [&str; 11] = [
    "", "d", "rlib", "rmeta", "exe", "dll", "so", "dylib", "a", "lib", "pdb",
];

/// The hash and extension of `file` when it is an output of crate `name` (`name-<hash>.<ext>`
/// or `libname-<hash>.<ext>`), such as `("1a2b3c4d", "rlib")`.
fn unit_file<'a>(file: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    let rest = file
        .strip_prefix("lib")
        .and_then(|rest| rest.strip_prefix(name))
        .or_else(|| file.strip_prefix(name))?
        .strip_prefix('-')?;
    let (hash, ext) = rest.split_once('.').unwrap_or((rest, ""));
    let hex = !hash.is_empty() && hash.chars().all(|c| c.is_ascii_hexdigit());
    (hex && UNIT_EXTENSIONS.contains(&ext)).then_some((hash, ext))
}

/// Whether the dependency file `path` (Cargo's `<name>-<hash>.d`) names `source` among the
/// files its first line lists, which are the files the compile read. A missing or unreadable
/// file counts as a match: the other outputs already matched the crate and kind.
fn reads_source(path: &Path, source: &str) -> bool {
    let Ok(file) = fs::File::open(path) else {
        return true;
    };
    let mut first = String::new();
    if io::BufRead::read_line(&mut io::BufReader::new(file), &mut first).is_err() {
        return true;
    }
    let Some((_, inputs)) = first.split_once(": ") else {
        return true;
    };
    inputs.split_whitespace().any(|input| input == source)
}

impl CompileArgs {
    /// Reads `args` (the compiler first). `None` for Cargo's probes, which ask the compiler for
    /// its version or its configuration and compile no crate.
    fn parse(args: &[String]) -> Option<Self> {
        let mut crate_name = None;
        let mut out_dir = None;
        let mut extra_filename = String::new();
        let mut emit = String::new();
        let mut crate_types = String::new();
        let mut source = None;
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
            } else if let Some(kinds) = value("--crate-type") {
                crate_types.push_str(&kinds);
                crate_types.push(',');
            } else if arg == "--test" {
                test = true;
            } else if source.is_none()
                && !arg.starts_with('-')
                && Path::new(arg).extension().is_some_and(|ext| ext == "rs")
            {
                source = Some(arg.clone());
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
        let links = emit.is_empty() || emit.split(',').any(|kind| kind.starts_with("link"));
        let mode = if clippy {
            "clippy"
        } else if test {
            "test"
        } else if !links {
            "check"
        } else {
            "build"
        };
        let types: Vec<&str> = crate_types.split(',').filter(|t| !t.is_empty()).collect();
        let output = if !links {
            Output::Metadata
        } else if test || types.contains(&"bin") {
            Output::Executable
        } else if types.contains(&"proc-macro") {
            Output::ProcMacro
        } else if types.iter().all(|t| *t == "lib" || *t == "rlib") {
            Output::Rlib
        } else {
            Output::Other
        };
        Some(Self {
            crate_name,
            mode,
            out_dir,
            extra_filename,
            output,
            source,
        })
    }

    /// What the unit's output directory already holds of this crate. A file of this unit, such
    /// as `libname-hash.rlib` or `name-hash.d`, means this compile rebuilds it. Otherwise an
    /// output of the same kind under another hash, whose dependency file names the same root
    /// source file, means Cargo gave the unit a new hash.
    ///
    /// The source file tells apart two crates of one name, such as the integration tests named
    /// `all` of two packages, or two versions of a registry crate (whose sources are in
    /// directories named for the version). The kind tells apart a library and its unit tests,
    /// which share both the name and the source. Some other units still look alike: the
    /// `cargo check` of a library and of its unit tests both write `.rmeta` files, and a crate
    /// that one build compiles with two sets of features has two hashes at once.
    fn built_before(&self) -> Before {
        let Some(dir) = &self.out_dir else {
            return Before::New;
        };
        let Ok(entries) = fs::read_dir(dir) else {
            return Before::New;
        };
        let mut others: std::collections::BTreeMap<String, Vec<&'static str>> =
            std::collections::BTreeMap::new();
        let stem = format!("{}{}", self.crate_name, self.extra_filename);
        let lib = format!("lib{stem}");
        for entry in entries.filter_map(Result::ok) {
            let file = entry.file_name();
            let file = file.to_string_lossy();
            // Cargo leaves the hash out of some binaries' names, so a unit's own files are
            // matched by name before any hash is read.
            let own_file = [&stem, &lib].iter().any(|prefix| {
                file.strip_prefix(prefix.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
            });
            if own_file {
                return Before::Rebuilt;
            }
            let Some((hash, ext)) = unit_file(&file, &self.crate_name) else {
                continue;
            };
            let ext = UNIT_EXTENSIONS.iter().find(|known| **known == ext);
            others
                .entry(hash.to_owned())
                .or_default()
                .extend(ext.copied());
        }
        let changed = others.iter().any(|(hash, extensions)| {
            self.output.among(extensions)
                && self.source.as_deref().is_none_or(|source| {
                    reads_source(&dir.join(format!("{}-{hash}.d", self.crate_name)), source)
                })
        });
        if changed {
            Before::HashChanged
        } else {
            Before::New
        }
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
