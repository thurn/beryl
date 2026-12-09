//! Writes the champion benchmark's corpus (`vellum_bench::lucca`): plays the champion's games
//! of every pairing and of Dandân, one game to a core, and writes the 36 pairing files and
//! `dandan.json` under `--out`, by default the crate's committed `corpus/`. A fixed seed
//! rebuilds byte-identical files.
//!
//! `ignite run --class batch --grows -- cargo run --profile search -p vellum_bench --bin lucca-corpus -- [--out DIR]`

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use vellum_bench::lucca::generate::{Job, file};
use vellum_bench::lucca::{corpus_dir, path, to_text};

/// The stack of a thread that searches: the search recurses deeply on some positions, as
/// `vellum_cli`'s workers say. The reservation costs no memory until it is used.
const STACK: usize = 256 << 20;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lucca-corpus: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = match args.as_slice() {
        [] => corpus_dir(),
        [flag, dir] if flag == "--out" => PathBuf::from(dir),
        _ => return Err("usage: lucca-corpus [--out DIR]".to_owned()),
    };
    let jobs = Job::all();
    // Every file that was made is written, so that a failure is easy to tell apart from the
    // rest and the files that did build can be compared.
    let (made, failed): (Vec<_>, Vec<_>) =
        generate(&jobs).into_iter().partition(|(_, r)| r.is_ok());
    let made: Vec<(Job, String)> = made
        .into_iter()
        .map(|(job, r)| (job, r.unwrap_or_default()))
        .collect();
    write(&out, &made)?;
    if failed.is_empty() {
        return Ok(());
    }
    let failed: Vec<String> = failed
        .into_iter()
        .map(|(job, r)| format!("{job:?}: {}", r.err().unwrap_or_default()))
        .collect();
    Err(failed.join("\n"))
}

/// Each job's file text or why it failed, in the order of `jobs`, the games played one to a
/// core. More workers start as Ignite's grant grows ([`cores`]), each taking jobs until none
/// is left.
fn generate(jobs: &[Job]) -> Vec<(Job, Result<String, String>)> {
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, Result<String, String>)>> = Mutex::new(Vec::new());
    let work = || {
        loop {
            let k = next.fetch_add(1, Ordering::Relaxed);
            let Some(&job) = jobs.get(k) else { break };
            let text = file(job).and_then(|f| to_text(&f));
            results.lock().unwrap().push((k, text));
            let n = done.fetch_add(1, Ordering::Relaxed) + 1;
            progress(&format!("file {n} of {}", jobs.len()));
        }
    };
    thread::scope(|scope| {
        let mut workers = 0;
        while next.load(Ordering::Relaxed) < jobs.len() {
            if workers < cores().min(jobs.len()) {
                thread::Builder::new()
                    .stack_size(STACK)
                    .spawn_scoped(scope, work)
                    .expect("a thread with a large stack starts");
                workers += 1;
            } else {
                thread::sleep(std::time::Duration::from_secs(2));
            }
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(k, _)| *k);
    results
        .into_iter()
        .map(|(k, text)| (jobs[k], text))
        .collect()
}

/// Writes each file under `out`.
fn write(out: &std::path::Path, files: &[(Job, String)]) -> Result<(), String> {
    for (job, text) in files {
        let path = path(out, job.pairing());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    eprintln!("{} files in {}", files.len(), out.display());
    Ok(())
}

/// Threads the games run on: one a core, within Ignite's grant when it runs under the daemon,
/// read again each time from the file the daemon keeps it in, since a grant may grow.
fn cores() -> usize {
    let available = thread::available_parallelism().map_or(1, usize::from);
    let file = std::env::var_os("IGNITE_CORES_FILE").and_then(|f| std::fs::read_to_string(f).ok());
    file.or_else(|| std::env::var("IGNITE_CORES").ok())
        .and_then(|v| v.trim().parse::<std::num::NonZeroUsize>().ok())
        .map_or(available, |grant| grant.get().min(available))
}

/// Reports progress on stderr, and to the file Ignite watches for it when there is one.
fn progress(line: &str) {
    eprintln!("{line}");
    if let Some(file) = std::env::var_os("IGNITE_PROGRESS_FILE") {
        let _ = std::fs::write(file, format!("{line}\n"));
    }
}
