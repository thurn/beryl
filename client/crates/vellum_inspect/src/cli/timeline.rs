//! `timeline` prints each script step and its start and end times as JSON lines.
//! `export` writes the recordings' messages as fixture files.

use std::fmt::Write;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use app_client::driver::TimelineStep;
use game_play::sound;
use kit_base::data::profiles::SizeClass;
use serde_json::Value;
use vellum_protocol::ipc::{FixtureMessage, STAGE_TIMINGS};
use vellum_protocol::protocol::Side;
use vellum_protocol::script::{Edge, own_timings};

use super::options::{self, Options, Usage, seat_word, side_of};
use super::{Printed, open_recording};
use crate::{pack, pages, recordings, runner};

/// The switch that prints every recording and seat to a file.
pub(super) const ALL: &str = "--all";

/// A number of milliseconds, from nanoseconds, to 3 decimal places.
fn ms(nanoseconds: u64) -> String {
    format!("{:.3}", nanoseconds as f64 / 1_000_000.0)
}

/// The text `s` as a JSON string.
fn string(s: &str) -> String {
    Value::String(s.to_owned()).to_string()
}

/// An edge of a step as a line names it.
fn edge_name(edge: Edge) -> &'static str {
    match edge {
        Edge::Start => "start",
        Edge::End => "end",
    }
}

/// A step's sounds as a JSON list of `[sound, edge, into]`, `into` 3 decimal places or null,
/// sorted by sound, edge and then `into` (none first), as `ui/scripts/timeline.mjs` sorts the
/// web interface's.
fn sounds(step: &TimelineStep) -> String {
    let mut cues: Vec<(&str, &str, Option<f64>)> = (step.sounds.iter())
        .map(|cue| (sound::name(cue.sound), edge_name(cue.edge), cue.into))
        .collect();
    cues.sort_by(|a, b| {
        (a.0, a.1)
            .cmp(&(b.0, b.1))
            .then(a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal))
    });
    let items: Vec<String> = (cues.iter())
        .map(|(name, edge, into)| {
            let into = into.map_or_else(|| "null".to_owned(), |into| format!("{into:.3}"));
            format!("[{},{},{into}]", string(name), string(edge))
        })
        .collect();
    format!("[{}]", items.join(","))
}

/// One step as a line of JSON whose keys are in a fixed order.
fn line(name: &str, seat: Side, step: &TimelineStep) -> String {
    let case = step
        .case
        .as_deref()
        .map_or_else(|| "null".to_owned(), string);
    let effects: Vec<String> = step
        .effects
        .iter()
        .map(|(effect, edge, into)| {
            let edge = edge_name(*edge);
            let into = into.map_or_else(String::new, |into| format!("+{into:.3}"));
            string(&format!("{effect}@{edge}{into}"))
        })
        .collect();
    format!(
        "{{\"recording\":{},\"seat\":{},\"view\":{},\"beat\":{},\"step\":{},\"verb\":{},\
         \"case\":{case},\"start\":{},\"end\":{},\"effects\":[{}],\"sounds\":{}{own}}}",
        string(name),
        string(seat_word(seat)),
        step.view,
        step.beat,
        step.index,
        string(step.verb.name()),
        ms(step.from),
        ms(step.to),
        effects.join(","),
        sounds(step),
        own = if step.own { ",\"own\":true" } else { "" },
    )
}

/// The lines of the recording `name` as `seat` sees it.
fn lines(name: &str, seat: Side, size_class: SizeClass) -> Result<Vec<String>, Usage> {
    let size = pages::usual_size(size_class).map_err(Usage)?;
    let mut page = pages::page(name, seat, size_class, size).map_err(Usage)?;
    Ok(page
        .timeline()
        .iter()
        .map(|step| line(name, seat, step))
        .collect())
}

pub(super) fn timeline(options: &Options) -> Result<Printed, Usage> {
    if options.switch(ALL) {
        return all(options);
    }
    let mut page = open_recording(options)?;
    let mut out = format!("{}\n", options.command_line());
    for step in page.timeline() {
        let text = line(options.name(), options.seat, &step);
        let _ = writeln!(out, "{text}");
    }
    Ok(Printed::text(out))
}

/// Writes the lines of every recording and seat to a file under the cache's `out` folder.
fn all(options: &Options) -> Result<Printed, Usage> {
    let names = recordings::names().map_err(Usage)?;
    let mut text = String::new();
    let mut recordings = 0;
    let mut count = 0;
    let mut previous: Option<&str> = None;
    for (name, seat) in &names {
        let seat = side_of(*seat);
        for line in lines(name, seat, options.size_class)? {
            text.push_str(&line);
            text.push('\n');
            count += 1;
        }
        if previous != Some(name.as_str()) {
            recordings += 1;
        }
        previous = Some(name);
    }
    let directory = pack::cache_dir().join("out");
    fs::create_dir_all(&directory).map_err(|e| Usage(format!("{}: {e}", directory.display())))?;
    let path = directory.join(run_file_name());
    fs::write(&path, text).map_err(|e| Usage(format!("{}: {e}", path.display())))?;
    Ok(Printed::text(format!(
        "{}\n{}\n{recordings} recordings, {count} lines\n",
        options.command_line(),
        path.display()
    )))
}

/// The name of the file that one `timeline --all` run writes: the time in nanoseconds and the
/// process ID keep concurrent runs from writing the same file in the shared cache.
fn run_file_name() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("timeline-{nanos}-{}.jsonl", std::process::id())
}

/// `messages` with the session's `stage_timings` response first, unless they hold one. The
/// recordings in the pack hold no such response, since the client reads the table of the steps
/// a prompt makes itself from `own_timings` directly. The web interface's timeline asks the
/// recording for it, and without it prints nothing for a recording whose prompts make steps.
fn with_own_timings(mut messages: Vec<FixtureMessage>) -> Vec<FixtureMessage> {
    let held = messages
        .iter()
        .any(|m| matches!(m, FixtureMessage::Response { command, .. } if command == STAGE_TIMINGS));
    if !held {
        messages.insert(0, FixtureMessage::response(STAGE_TIMINGS, &own_timings()));
    }
    messages
}

pub(super) fn export(options: &Options) -> Result<Printed, Usage> {
    let directory = match options.rest.as_slice() {
        [directory] => PathBuf::from(directory),
        _ => {
            return Err(Usage(
                "export takes one argument, the directory to write to, as in \
                 `just client export /tmp/recordings`"
                    .to_owned(),
            ));
        }
    };
    let mut names = recordings::names().map_err(Usage)?;
    if let Some(only) = options.value("--only") {
        names.retain(|(name, _)| name == only);
        if crate::stories::is_recording_story(only) {
            names.push((only.to_owned(), vellum_protocol::Seat::P0));
        }
        if names.is_empty() {
            return Err(Usage(format!(
                "--only {only}: no recording has that name; `just client list` names them"
            )));
        }
    }
    fs::create_dir_all(&directory).map_err(|e| Usage(format!("{}: {e}", directory.display())))?;
    // Export recordings in parallel within the command's CPU grant.
    let written = runner::each(&names, |(name, seat)| -> Result<(), Usage> {
        let seat = side_of(*seat);
        let recording = pages::uncached_recording(name, seat).map_err(Usage)?;
        let json = serde_json::to_string(&with_own_timings(recording.0))
            .map_err(|e| Usage(format!("{name}: {e}")))?;
        let file = directory.join(format!(
            "{}.{}.json",
            name.replace('/', "__"),
            options::seat_word(seat)
        ));
        fs::write(&file, json).map_err(|e| Usage(format!("{}: {e}", file.display())))
    });
    let files = written.len();
    written.into_iter().collect::<Result<Vec<()>, Usage>>()?;
    Ok(Printed::text(format!(
        "{}\n{}\n{files} files\n",
        options.command_line(),
        directory.display()
    )))
}

#[doc(hidden)]
pub mod internal_tests {
    use super::run_file_name;

    pub fn two_runs_never_share_a_file() {
        let first = run_file_name();
        std::thread::sleep(std::time::Duration::from_micros(10));
        assert_ne!(first, run_file_name());
        assert!(
            first.ends_with(&format!("-{}.jsonl", std::process::id())),
            "{first}"
        );
    }
}
