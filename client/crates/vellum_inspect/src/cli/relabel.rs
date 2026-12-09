//! `just client relabel`: rewrites stories and fixture files recorded before message ids, in
//! place, and reports each choice it made between messages and each string it left literal
//! (`crate::relabel`).

use std::fmt::Write;
use std::path::PathBuf;

use super::Printed;
use super::options::{Options, Usage};
use crate::relabel::{self, Matcher, Report};

pub(super) const DRY_RUN: &str = "--dry-run";

pub(super) fn run(options: &Options) -> Result<Printed, Usage> {
    if options.rest.is_empty() {
        return Err(Usage(
            "relabel needs the story or fixture files to rewrite".to_owned(),
        ));
    }
    let dry = options.switch(DRY_RUN);
    let matcher = Matcher::english();
    let mut out = format!("just client relabel {}\n", options.rest.join(" "));
    let mut total = 0;
    let mut files = 0;
    for name in &options.rest {
        let path = resolve(name);
        let text = std::fs::read_to_string(&path)
            .map_err(|error| Usage(format!("read {}: {error}", path.display())))?;
        let mut report = Report::default();
        let rewritten = if path.extension().is_some_and(|ext| ext == "json") {
            relabel::fixture(&matcher, &text, &mut report)
        } else {
            relabel::story(&matcher, &text, &mut report)
        }
        .map_err(|error| Usage(format!("{name}: {error}")))?;
        out.push_str(&report.text(name));
        total += report.rewritten;
        if rewritten != text {
            files += 1;
            if !dry {
                std::fs::write(&path, rewritten)
                    .map_err(|error| Usage(format!("write {}: {error}", path.display())))?;
            }
        }
    }
    let verb = if dry { "would rewrite" } else { "rewrote" };
    let _ = writeln!(out, "{verb} {total} strings in {files} files");
    Ok(Printed::text(out))
}

/// `name` as given, or from the checkout's root when it is relative and not found from here.
fn resolve(name: &str) -> PathBuf {
    let path = PathBuf::from(name);
    if path.is_relative() && !path.exists() {
        crate::recordings::root().join(path)
    } else {
        path
    }
}
