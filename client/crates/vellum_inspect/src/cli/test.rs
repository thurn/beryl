//! `test`: every interface test whose name starts with a prefix, at the check times or on every
//! tick (docs/vellum-3d.md, "Test speed"). The tests themselves are in [`crate::runner`].

use std::collections::BTreeSet;
use std::fmt::Write;
use std::io::Write as _;
use std::time::{Duration, Instant};

use app_client::driver::Mode;
use app_client::settings::FontScale;
use kit_base::data::profiles::SizeClass;
use kit_probe::agent::{Judged, Rule};
use serde_json::{Value, json};

use super::options::{self, Options, Usage};
use super::{Printed, milliseconds};
use crate::faults::{Changes, Comparison, Listed};
use crate::locale::Locale;
use crate::pages::{self, Windows};
use crate::runner::{self, Frames, Limits, Outcome, Test};

/// How many faults `test` prints before it gives a count of the rest.
const MOST_FAULTS: usize = 20;

/// How many of the slowest tests the report names.
const SLOWEST: usize = 3;

/// The switch that checks every tick instead of the check times.
pub(super) const EVERY_TICK: &str = "--every-tick";

/// The switch that lowers the entries of `data/client/test-faults/` to what was found.
pub(super) const UPDATE: &str = "--update";

/// The switch that, beside [`UPDATE`], also raises and adds entries.
pub(super) const RAISE: &str = "--raise";

/// The option that stops the run from starting a test after this many seconds. The fast check
/// passes the time left before its hard limit, which kills a step still running and reports
/// nothing of it: after a long shared build the step was cut off in 141 of 330 fast checks on
/// 2026-11-16. With this option the tests already started finish, the rest are named as
/// deferred to the the client sweep, and the run is judged as a prefix's run is, on the tests it
/// played.
pub(super) const STOP_AFTER: &str = "--stop-after";

/// The switch that plays only the phone windows of the matrix. Without it a run plays the
/// desktop and the phone windows.
pub(super) const COMPACT_ONLY: &str = "--phone-only";

/// The switch that prints the names of the tests the rest of the command line would play, one
/// a line, and plays none.
pub(super) const LIST: &str = "--list";

/// The switch that runs the full pack.
pub(super) const ALL: &str = "--all";

/// Runs the frame schedule for the default native matrix and evaluates its limits.
pub(super) const FRAME_LIMITS: &str = "--frame-limits";

/// The option that plays exactly the tests named in a file, one name a line, or on standard
/// input when the path is `-`. A name may begin with `client:` and end with a locale
/// (`/doubled`, `/japanese`). One run plays them all, so a batch of tests from several
/// recordings and locales pays for the process start and the card store once.
pub(super) const TESTS_FILE: &str = "--tests-file";

/// How many rules the closing summary names as having the most listed faults.
const MOST_RULES: usize = 3;

/// One fault or error, as printed, and how many more tests found it.
struct Found {
    /// The printed fault, with the test that found it first.
    text: String,
    /// What the JSON output gives for it.
    row: Value,
    /// What makes two tests' findings the same: the recording, then the rule and the elements,
    /// or the error.
    key: (String, String),
    more: usize,
}

pub(super) fn test(options: &Options) -> Result<Printed, Usage> {
    let prefix = match options.rest.as_slice() {
        [] => "",
        [prefix] => prefix.as_str(),
        _ => {
            return Err(Usage(format!(
                "test takes at most one prefix of a test's name, not {}",
                options.rest.join(" ")
            )));
        }
    };
    if options.value(TESTS_FILE).is_some() {
        if !prefix.is_empty() {
            return Err(Usage(format!("{TESTS_FILE} does not go with a prefix")));
        }
        reject_with_tests_file(options)?;
    }
    if options.switch(FRAME_LIMITS) {
        frame_limits(options, prefix)
    } else {
        audit(options, prefix)
    }
}

fn resolve_variant(options: &Options, prefix: &str) -> Result<(Locale, FontScale), Usage> {
    let (prefix_base, prefix_scale) = crate::font_scale::from_test_name(prefix);
    let font_scale = match prefix_scale {
        FontScale::Normal => options.font_scale,
        scale => scale,
    };
    let locale = match Locale::from_test_name(prefix_base).1 {
        Locale::English => options.locale,
        locale => locale,
    };
    if locale != Locale::English && font_scale != FontScale::Normal {
        return Err(Usage(
            "cannot combine --locale with --font-scale".to_owned(),
        ));
    }
    Ok((locale, font_scale))
}

#[allow(clippy::too_many_lines)]
fn audit(options: &Options, prefix: &str) -> Result<Printed, Usage> {
    let (mode, windows) = switches(options)?;
    let (locale, font_scale) = resolve_variant(options, prefix)?;
    let default_matrix = windows == Windows::All;
    let stop = stop(options)?;
    let all = options.switch(ALL);
    let named = options.value(TESTS_FILE);
    let tests = match named {
        Some(path) => named_tests(path)?,
        None => selected_tests(prefix, windows, all, locale, font_scale)?,
    };
    if options.switch(LIST) {
        return Ok(list_tests(&tests));
    }
    // The limits are medians over the whole default matrix, which a chosen list is not.
    let limits = if named.is_none()
        && locale == Locale::English
        && font_scale == FontScale::Normal
        && mode == Mode::AtCheckTimes
        && !matches!(windows, Windows::Profile(_))
    {
        Some(Limits::read().map_err(Usage)?)
    } else {
        None
    };
    // Both modes are held to the one list: the differential test requires that the check times
    // find every fault the every-tick run finds.
    let mut listed = if matches!(windows, Windows::Profile(_)) {
        None
    } else {
        Some(Listed::read().map_err(Usage)?)
    };
    let started = Instant::now();
    let outcomes = runner::run_until(&tests, mode, stop);
    let seconds = started.elapsed().as_secs_f64();
    let deferred = tests.len() - outcomes.len();
    // Check the median for a complete window matrix. Only the full pack may drop
    // allowlist entries for recordings that were not played.
    let complete = prefix.is_empty() && named.is_none() && deferred == 0 && default_matrix;
    let every_test = all && complete;
    let over = limits.map_or_else(Vec::new, |limits| limits.over(&outcomes, complete));
    let mut changes = None;
    if let Some(listed) = listed.as_mut().filter(|_| options.switch(UPDATE)) {
        let done = listed.update(&outcomes, every_test, options.switch(RAISE));
        if done.any() {
            listed.write().map_err(Usage)?;
        }
        changes = Some(done);
    }
    let update = update_command(prefix, all, locale, font_scale);
    let comparison = listed
        .as_ref()
        .map(|listed| listed.compare(&outcomes, every_test, &update));
    // What is printed is each fault the list does not allow, not the thousands it does.
    let shown: Vec<Outcome> = match &listed {
        Some(listed) => outcomes
            .iter()
            .map(|o| Outcome {
                faults: listed.excess(o),
                ..o.clone()
            })
            .collect(),
        None => outcomes.clone(),
    };
    let mut slowest: Vec<&Outcome> = outcomes.iter().collect();
    slowest.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    slowest.truncate(SLOWEST);
    let failed = shown.iter().filter(|o| !o.passed()).count()
        + comparison.as_ref().map_or(0, |c| {
            let mut tests: Vec<&str> = c.over.iter().map(|(t, _)| t.as_str()).collect();
            tests.dedup();
            tests.len()
        });
    let failing = failing(&shown, comparison.as_ref());
    log(&outcomes, &failing);
    let report = Report {
        command: options.command_line(),
        found: grouped(&shown),
        over,
        comparison: comparison.unwrap_or_default(),
        summary: listed.as_ref().map(|l| l.summary(MOST_RULES)),
        changes,
        slowest,
        frames: Frames::of(&outcomes),
        failed,
        outcomes: &outcomes,
        failing,
        deferred,
        seconds,
    };
    let fault = report.failed > 0 || !report.over.is_empty();
    let text = if options.json {
        report.json()
    } else {
        report.text()
    };
    Ok(Printed { text, fault })
}

/// The command that lowers the fault list to what a run of this prefix found.
fn update_command(prefix: &str, all: bool, locale: Locale, font_scale: FontScale) -> String {
    let locale_flag = match locale {
        Locale::English => String::new(),
        locale => format!(" --locale {}", locale.name()),
    };
    let scale_flag = match font_scale {
        FontScale::Normal => String::new(),
        scale => format!(" --font-scale {}", scale.percent()),
    };
    format!(
        "just client test{}{locale_flag}{scale_flag} {UPDATE}",
        if prefix.is_empty() && all {
            format!(" {ALL}")
        } else if prefix.is_empty() {
            String::new()
        } else {
            format!(" {prefix}")
        }
    )
}

fn list_tests(tests: &[Test]) -> Printed {
    Printed::text(
        tests
            .iter()
            .map(|test| test.name() + "\n")
            .collect::<String>(),
    )
}

fn frame_limits(options: &Options, prefix: &str) -> Result<Printed, Usage> {
    let (mode, windows) = switches(options)?;
    if !prefix.is_empty()
        || windows != Windows::All
        || options.switch(ALL)
        || stop(options)?.is_some()
        || mode != Mode::AtCheckTimes
        || options.locale != Locale::English
        || options.font_scale != FontScale::Normal
        || options.switch(UPDATE)
    {
        return Err(Usage(format!(
            "{FRAME_LIMITS} needs the default test matrix"
        )));
    }
    let tests = selected_tests(prefix, windows, false, Locale::English, FontScale::Normal)?;
    if options.switch(LIST) {
        return Ok(list_tests(&tests));
    }
    let limits = Limits::read().map_err(Usage)?;
    let outcomes = runner::frame_counts(&tests);
    if let Some(failed) = outcomes.iter().find(|outcome| outcome.error.is_some()) {
        return Err(Usage(format!(
            "{}: {}",
            failed.test.name(),
            failed.error.as_deref().unwrap_or_default()
        )));
    }
    let over = limits.over(&outcomes, true);
    let fault = !over.is_empty();
    let tests = outcomes.len();
    let fixture_audit_median = runner::fixture_audit_median(&outcomes).unwrap_or(0);
    let most_audit_frames = outcomes
        .iter()
        .map(Outcome::audit_frames)
        .max()
        .unwrap_or(0);
    let text = if options.json {
        json!({
            "tests": tests,
            "over_limits": over,
            "fixture_median_frames": runner::fixture_median(&outcomes),
            "most_frames": Frames::of(&outcomes).map(|frames| frames.most),
            "fixture_median_audit_frames": fixture_audit_median,
            "most_audit_frames": most_audit_frames,
        })
        .to_string()
    } else if fault {
        over.join("\n")
    } else {
        format!(
            "{tests} tests within frame limits (fixture median {fixture_audit_median}, \
             maximum {most_audit_frames} audit frames)"
        )
    };
    Ok(Printed { text, fault })
}

/// Flags that choose tests by another route, which `--tests-file` replaces.
fn reject_with_tests_file(options: &Options) -> Result<(), Usage> {
    for flag in [ALL, COMPACT_ONLY, FRAME_LIMITS] {
        if options.switch(flag) {
            return Err(Usage(format!("{TESTS_FILE} does not go with {flag}")));
        }
    }
    if options.value(options::PROFILE).is_some() {
        return Err(Usage(format!(
            "{TESTS_FILE} does not go with {}",
            options::PROFILE
        )));
    }
    if options.locale != Locale::English {
        return Err(Usage(format!(
            "{TESTS_FILE} does not go with --locale; end a name with /doubled or /japanese"
        )));
    }
    if options.font_scale != FontScale::Normal {
        return Err(Usage(format!(
            "{TESTS_FILE} does not go with --font-scale; end a name with /@150"
        )));
    }
    Ok(())
}

/// The tests a `--tests-file` names, in the order named, each once.
///
/// # Errors
///
/// When the file cannot be read, names no test, or names a test that does not exist.
fn named_tests(path: &str) -> Result<Vec<Test>, Usage> {
    let content = if path == "-" {
        std::io::read_to_string(std::io::stdin())
    } else {
        std::fs::read_to_string(path)
    }
    .map_err(|error| Usage(format!("cannot read {TESTS_FILE} {path}: {error}")))?;
    let mut names: Vec<String> = Vec::new();
    for line in content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let name = runner::full_name(line);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if names.is_empty() {
        return Err(Usage(format!("{TESTS_FILE} {path} names no test")));
    }
    // Each variant's list is built once, however many names it serves, and only over the
    // recordings the names play.
    let mut variants: Vec<((Locale, FontScale), BTreeSet<String>)> = Vec::new();
    for name in &names {
        let (base, font_scale) = crate::font_scale::from_test_name(name);
        let (base, locale) = Locale::from_test_name(base);
        // `<recording>/<seat>/<window>`, and a recording's own name may hold slashes.
        let Some(recording) = base
            .strip_prefix(runner::PREFIX)
            .and_then(|base| base.rsplitn(3, '/').nth(2))
        else {
            continue;
        };
        let variant = (locale, font_scale);
        let at = (variants.iter().position(|(seen, _)| *seen == variant)).unwrap_or_else(|| {
            variants.push((variant, BTreeSet::new()));
            variants.len() - 1
        });
        variants[at].1.insert(recording.to_owned());
    }
    let mut by_name = std::collections::HashMap::new();
    for ((locale, font_scale), among) in &variants {
        for test in runner::tests_with_options("", Some(among), Windows::All, *locale, *font_scale)
            .map_err(Usage)?
        {
            by_name.insert(test.name(), test);
        }
    }
    let mut unknown = Vec::new();
    let mut tests = Vec::new();
    for name in names {
        match by_name.remove(&name) {
            Some(test) => tests.push(test),
            None => unknown.push(name),
        }
    }
    if !unknown.is_empty() {
        return Err(Usage(format!(
            "{TESTS_FILE} names tests that do not exist; `just client test --list` prints \
             the names:\n{}",
            unknown
                .iter()
                .map(|name| format!("  {name}"))
                .collect::<Vec<_>>()
                .join("\n")
        )));
    }
    Ok(tests)
}

/// The interface tests requested by the prefix, full-pack flag or default corpus.
fn selected_tests(
    prefix: &str,
    windows: Windows,
    all: bool,
    locale: Locale,
    font_scale: FontScale,
) -> Result<Vec<Test>, Usage> {
    let mut tests =
        runner::tests_with_options(prefix, None, windows, locale, font_scale).map_err(Usage)?;
    if prefix.is_empty() && !all && !matches!(windows, Windows::Profile(_)) {
        let corpus = crate::corpus::read().map_err(Usage)?;
        tests.retain(|test| {
            corpus.contains(&test.recording)
                || (locale == Locale::English && crate::recordings::standalone(&test.recording))
        });
    }
    if tests.is_empty() {
        return Err(nothing_matches(prefix)?);
    }
    Ok(tests)
}

/// When [`STOP_AFTER`] says the run stops starting tests, if it was given.
fn stop(options: &Options) -> Result<Option<Instant>, Usage> {
    let Some(text) = options.value(STOP_AFTER) else {
        return Ok(None);
    };
    if options.switch(UPDATE) {
        return Err(Usage(format!(
            "{UPDATE} needs every test's faults, so it does not go with {STOP_AFTER}"
        )));
    }
    match text.parse::<f64>() {
        Ok(seconds) if seconds.is_finite() => Ok(Some(
            Instant::now() + Duration::from_secs_f64(seconds.max(0.0)),
        )),
        _ => Err(Usage(format!(
            "{STOP_AFTER} takes a number of seconds, not {text}"
        ))),
    }
}

/// The mode and the windows `test`'s switches choose.
///
/// # Errors
///
/// When two switches do not go together.
fn switches(options: &Options) -> Result<(Mode, Windows), Usage> {
    if options.switch(RAISE) && !options.switch(UPDATE) {
        return Err(Usage(format!("{RAISE} goes beside {UPDATE}")));
    }
    if options.switch(UPDATE) && options.switch(EVERY_TICK) {
        return Err(Usage(format!(
            "{UPDATE} lists the faults found at the check times, so it does not go with \
             {EVERY_TICK}"
        )));
    }
    // A phone-only run is never the whole matrix, so writing the list could drop desktop entries.
    if options.switch(COMPACT_ONLY) && options.switch(UPDATE) {
        return Err(Usage(format!(
            "{UPDATE} needs the full matrix, so it does not go with {COMPACT_ONLY}"
        )));
    }
    let compact_only = options.switch(COMPACT_ONLY);
    let windows = if let Some(name) = options.value(options::PROFILE) {
        if compact_only {
            return Err(Usage(format!("--profile does not go with {COMPACT_ONLY}")));
        }
        for flag in [ALL, UPDATE] {
            if options.switch(flag) {
                return Err(Usage(format!("--profile does not go with {flag}")));
            }
        }
        Windows::Profile(pages::inspection_profile(name).map_err(Usage)?)
    } else if compact_only {
        Windows::Class(SizeClass::Compact)
    } else {
        Windows::All
    };
    let mode = if options.switch(EVERY_TICK) {
        Mode::EveryTick
    } else {
        Mode::AtCheckTimes
    };
    Ok((mode, windows))
}

/// What a run of tests found, to be printed.
struct Report<'a> {
    /// The command that runs the same tests again.
    command: String,
    outcomes: &'a [Outcome],
    found: Vec<Found>,
    /// What is over the frame limits, one sentence each.
    over: Vec<String>,
    /// How the faults compare with `data/client/test-faults/`; empty when it is not held.
    comparison: Comparison,
    /// How many tests have a listed fault and the rules with the most, when the list is held.
    summary: Option<(usize, Vec<(String, usize)>)>,
    /// What `--update` changed in the list.
    changes: Option<Changes>,
    slowest: Vec<&'a Outcome>,
    frames: Option<Frames>,
    failed: usize,
    /// The names of the tests that fail ([`failing`]), for the JSON output's `results`.
    failing: BTreeSet<String>,
    /// How many tests had not started when `--stop-after` passed.
    deferred: usize,
    /// The run's time on the clock.
    seconds: f64,
}

impl Report<'_> {
    fn frames(&self) -> usize {
        self.outcomes.iter().map(|o| o.frames).sum()
    }

    /// What each rule judged over every test.
    fn judged(&self) -> Judged {
        let mut judged = Judged::default();
        for outcome in self.outcomes {
            judged += &outcome.judged;
        }
        judged
    }

    fn median(&self) -> usize {
        self.frames.as_ref().map_or(0, |f| f.median)
    }

    /// The tests' time on their threads' clocks, in milliseconds a test.
    fn test_ms(&self) -> f64 {
        let seconds: f64 = self.outcomes.iter().map(|o| o.seconds).sum();
        seconds * 1000.0 / self.outcomes.len().max(1) as f64
    }

    fn json(&self) -> String {
        let value = json!({
            "command": self.command,
            "tests": self.outcomes.len(),
            "deferred": self.deferred,
            "failed": self.failed,
            "frames": self.frames(),
            "median_frames": self.median(),
            "most_frames": self.frames.as_ref().map(|f| f.most),
            "costliest": self.frames.as_ref().map(|f| f.costliest.clone()),
            "faults": self.found.iter().map(|f| {
                let mut row = f.row.clone();
                row["more_tests"] = json!(f.more);
                row
            }).collect::<Vec<_>>(),
            "over_limits": self.over,
            "over_listed": self.comparison.over.iter().map(|(_, why)| why).collect::<Vec<_>>(),
            "listed_too_high": self.comparison.high.iter().map(|(_, why)| why).collect::<Vec<_>>(),
            "listed_tests": self.summary.as_ref().map(|(tests, _)| *tests),
            "listed_rules": self.summary.as_ref().map(|(_, rules)| {
                rules.iter().map(|(rule, n)| json!({ "rule": rule, "faults": n })).collect::<Vec<_>>()
            }),
            "updated": self.changes.as_ref().map(|c| json!({
                "lowered": c.lowered,
                "removed": c.removed,
                "raised": c.raised,
                "added": c.added,
            })),
            "slowest": self.slowest.iter().map(|o| json!({
                "test": o.test.name(),
                "seconds": o.seconds,
                "frames": o.frames,
            })).collect::<Vec<_>>(),
            // Every test played and whether it passed, as the run log has them, so that
            // a caller can tell which recordings pass from both seats in every window.
            "results": self.outcomes.iter().map(|o| {
                let name = o.test.name();
                let outcome = if self.failing.contains(&name) { "fail" } else { "pass" };
                json!({ "test": name, "outcome": outcome })
            }).collect::<Vec<_>>(),
            "seconds": self.seconds,
            "test_ms": self.test_ms(),
            "judged": Rule::ALL.iter().map(|&rule| {
                let count = self.judged().of(rule);
                json!({ "rule": rule.word(), "frames": count.frames, "elements": count.elements })
            }).collect::<Vec<_>>(),
        });
        format!("{value}\n")
    }

    fn text(&self) -> String {
        let mut out = format!("{}\n", self.command);
        for f in self.found.iter().take(MOST_FAULTS) {
            let mut lines = f.text.lines();
            let first = lines.next().unwrap_or_default();
            if f.more > 0 {
                let _ = writeln!(out, "{first}  (and {} more tests)", f.more);
            } else {
                let _ = writeln!(out, "{first}");
            }
            for line in lines {
                let _ = writeln!(out, "{line}");
            }
        }
        if self.found.len() > MOST_FAULTS {
            let _ = writeln!(out, "... {} more faults", self.found.len() - MOST_FAULTS);
        }
        for line in &self.over {
            let _ = writeln!(out, "OVER {line}");
        }
        for (_, line) in self.comparison.over.iter().take(MOST_FAULTS) {
            let _ = writeln!(out, "OVER {line}");
        }
        for (_, line) in self.comparison.high.iter().take(MOST_FAULTS) {
            let _ = writeln!(out, "TOO HIGH {line}");
        }
        if let Some(c) = &self.changes {
            if c.any() {
                let _ = writeln!(
                    out,
                    "updated data/client/test-faults/: {} lowered, {} removed, {} raised, \
                     {} added",
                    c.lowered, c.removed, c.raised, c.added
                );
            } else {
                let _ = writeln!(out, "data/client/test-faults/ is unchanged");
            }
        }
        if self.outcomes.len() > SLOWEST {
            let named: Vec<String> = self
                .slowest
                .iter()
                .map(|o| format!("{} {:.1}s", o.test.name(), o.seconds))
                .collect();
            let _ = writeln!(out, "slowest: {}", named.join(", "));
        }
        let judged = self.judged();
        let counts: Vec<String> = Rule::ALL
            .iter()
            .map(|&rule| {
                let count = judged.of(rule);
                format!("{} {}/{}", rule.word(), count.frames, count.elements)
            })
            .collect();
        let _ = writeln!(
            out,
            "judged, in frames (scripts for the segment checks) / elements: {}",
            counts.join(", ")
        );
        let count =
            |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let _ = writeln!(
            out,
            "{}, {} failed, {}; {} frames, median {} a test ({} for the recorded fixtures); \
             {:.1}s, {:.1} test-ms a test",
            count(self.outcomes.len(), "test", "tests"),
            self.failed,
            count(self.found.len(), "different fault", "different faults"),
            self.frames(),
            self.median(),
            runner::fixture_median(self.outcomes).unwrap_or(0),
            self.seconds,
            self.test_ms(),
        );
        if self.deferred > 0 {
            let _ = writeln!(
                out,
                "{} deferred to the the client sweep: not started before {STOP_AFTER} passed",
                count(self.deferred, "test", "tests"),
            );
        }
        if let Some((tests, rules)) = &self.summary {
            let most: Vec<String> = rules
                .iter()
                .map(|(rule, n)| format!("{rule} ({n})"))
                .collect();
            let _ = writeln!(
                out,
                "{} a listed fault{}",
                count(*tests, "test has", "tests have"),
                if most.is_empty() {
                    String::new()
                } else {
                    format!("; most listed: {}", most.join(", "))
                },
            );
        }
        out
    }
}

/// Every fault and error in `outcomes`, each once with the number of other tests that found
/// it, in the order the tests are named.
fn grouped(outcomes: &[Outcome]) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    let mut add = |f: Found| match found.iter_mut().find(|known| known.key == f.key) {
        Some(known) => known.more += 1,
        None => found.push(f),
    };
    for outcome in outcomes {
        let test = &outcome.test;
        if let Some(why) = &outcome.error {
            add(Found {
                text: format!("ERROR {}\n  {why}", test.name()),
                row: json!({ "test": test.name(), "error": why }),
                key: (test.recording.clone(), format!("error {why}")),
                more: 0,
            });
        }
        let name = test.name();
        let mut repro = format!("just client tree {}", options::quote(&name));
        if let Some(profile) = test.profile {
            let _ = write!(repro, " --profile {}", options::quote(profile.name()));
        }
        for fault in &outcome.faults {
            let locators: Vec<&str> = fault.elements.iter().map(|e| e.locator.as_str()).collect();
            let printed = fault.print_repro(&name, &repro);
            let show = printed
                .lines()
                .last()
                .and_then(|line| line.trim().strip_prefix("show: "));
            add(Found {
                row: json!({
                    "test": name,
                    "rule": fault.rule.word(),
                    "t_ms": milliseconds(fault.at),
                    "message": fault.message,
                    "elements": locators,
                    "show": show,
                }),
                text: printed,
                key: (
                    test.recording.clone(),
                    format!("{} {}", fault.rule.word(), locators.join(" and ")),
                ),
                more: 0,
            });
        }
    }
    found
}

/// The names of the tests that fail: those that errored or have a fault the list does not
/// allow (`shown`) or a count over its entry. Stale entries are reported separately.
fn failing(shown: &[Outcome], comparison: Option<&Comparison>) -> BTreeSet<String> {
    let mut failing: BTreeSet<String> = shown
        .iter()
        .filter(|o| !o.passed())
        .map(|o| o.test.name())
        .collect();
    if let Some(comparison) = comparison {
        failing.extend(comparison.over.iter().map(|(name, _)| name.clone()));
    }
    failing
}

/// Gives each test's result to the run log, through the file `$VELLUM_CHECK_RESULTS` names,
/// when a run of the checks asked for results. Logging never fails the tests.
fn log(outcomes: &[Outcome], failing: &BTreeSet<String>) {
    let Some(path) = std::env::var_os("VELLUM_CHECK_RESULTS") else {
        return;
    };
    let logged = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut file| file.write_all(runner::results(outcomes, failing).as_bytes()));
    if let Err(e) = logged {
        eprintln!("run log: not written: {e}");
    }
}

/// The error for a prefix no test's name starts with, naming the nearest recordings.
fn nothing_matches(prefix: &str) -> Result<Usage, Usage> {
    let names = crate::scene::names(prefix.trim_start_matches(runner::PREFIX)).map_err(Usage)?;
    let mut unique: Vec<&str> = names.iter().map(|(n, _)| n.as_str()).collect();
    unique.dedup();
    let wanted = runner::full_name(prefix);
    let recording = wanted.trim_start_matches(runner::PREFIX);
    Ok(Usage(format!(
        "no test's name starts with '{wanted}'. Tests are named \
         client:<recording>/<seat>/<width>x<height>; the nearest recordings are:\n{}",
        options::nearest(recording, &unique)
            .iter()
            .map(|n| format!("  {n}"))
            .collect::<Vec<_>>()
            .join("\n")
    )))
}
