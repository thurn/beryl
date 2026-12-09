//! The faults the interface tests are allowed to have today: `data/client/test-faults/<variant>.json`,
//! one file per window/locale/scale variant, each `{"tests": {"<test name>": {"<rule word>": <count>}}}`.
//!
//! The client's interface is built in milestones, and some interface checks fail on a recording
//! until the milestone that builds the verb, mark or placement it shows. The list lets
//! `just client test` pass today while still failing for any fault that is not on it, and for a
//! count that is over its entry. An entry whose count is now too high is reported with the
//! command that lowers it, so the allowance can be removed after the fault is fixed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use app_client::settings::FontScale;
use kit_probe::agent::Fault;

use crate::font_scale;
use crate::locale::Locale;
use crate::recordings;
use crate::runner::Outcome;

fn test_variant(name: &str) -> (Locale, FontScale) {
    let (base, font_scale) = font_scale::from_test_name(name);
    let (_, locale) = Locale::from_test_name(base);
    (locale, font_scale)
}

/// The count of faults of each rule, by the rule's word.
pub type Counts = BTreeMap<String, usize>;

/// The listed faults of every test.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    /// Test name to the count of faults of each rule. No entry is empty.
    pub tests: BTreeMap<String, Counts>,
}

/// How a run's faults compare with the list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// Each fault count over its entry or not listed at all: the test's name, then a sentence.
    pub over: Vec<(String, String)>,
    /// Each entry that is now too high: the test's name, then a sentence.
    pub high: Vec<(String, String)>,
}

/// What an update did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub lowered: usize,
    pub removed: usize,
    pub raised: usize,
    pub added: usize,
}

impl Changes {
    #[must_use]
    pub fn any(&self) -> bool {
        self.lowered + self.removed + self.raised + self.added > 0
    }
}

/// The count of faults of each rule in `faults`.
#[must_use]
pub fn counts(faults: &[Fault]) -> Counts {
    let mut counts = Counts::new();
    for fault in faults {
        *counts.entry(fault.rule.word().to_owned()).or_default() += 1;
    }
    counts
}

/// The environment variable that names another list (a directory of `<variant>.json` files or
/// a single `.json` file) than `data/client/test-faults`, for the tests of `test` itself.
pub const PATH_VARIABLE: &str = "VELLUM_TEST_FAULTS";

/// The path of `data/client/test-faults`, or of the list [`PATH_VARIABLE`] names.
#[must_use]
pub fn path() -> PathBuf {
    if let Some(path) = std::env::var_os(PATH_VARIABLE) {
        return PathBuf::from(path);
    }
    recordings::root().join("data/client/test-faults")
}

/// The per-variant bucket filename stem for a test name such as
/// `client:<recording>/<seat>/<window>[/<locale>]`. Keeping each window, locale and scale
/// variant in its own file prevents unrelated branches from conflicting in one sorted JSON file.
#[must_use]
pub fn bucket(name: &str) -> String {
    let after_seat = ["/you/", "/opponent/"]
        .into_iter()
        .filter_map(|marker| name.rfind(marker).map(|i| i + marker.len()))
        .max();
    match after_seat.map(|start| &name[start..]) {
        Some(variant) if !variant.is_empty() => variant.replace('/', "-"),
        _ => "other".to_owned(),
    }
}

impl Listed {
    /// The list as the directory (or single file) holds it.
    ///
    /// # Errors
    ///
    /// When the path cannot be read or is not a valid fault list.
    pub fn read() -> Result<Self, String> {
        Self::read_from(&path())
    }

    /// Reads the list from `path`, which may be a directory of `<variant>.json` files or a single
    /// JSON file.
    ///
    /// # Errors
    ///
    /// When any file cannot be read or parsed, or a test appears in more than one file.
    pub fn read_from(path: &Path) -> Result<Self, String> {
        if !path.is_dir() {
            let text =
                std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            return Self::parse(&text).map_err(|e| format!("{}: {e}", path.display()));
        }
        let mut files: Vec<PathBuf> = std::fs::read_dir(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("{}: {e}", path.display()))?
            .into_iter()
            .map(|entry| entry.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
            .collect();
        files.sort();
        let mut tests = BTreeMap::new();
        for file in files {
            let text =
                std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let part = Self::parse(&text).map_err(|e| format!("{}: {e}", file.display()))?;
            for (name, entry) in part.tests {
                if tests.insert(name.clone(), entry).is_some() {
                    return Err(format!(
                        "{}: duplicate test `{name}` across fault files",
                        file.display()
                    ));
                }
            }
        }
        Ok(Self { tests })
    }

    /// The list in `text`.
    ///
    /// # Errors
    ///
    /// When `text` is not `{"tests": {name: {rule: count}}}`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let tests = serde_json::from_value(value["tests"].clone())
            .map_err(|e| format!("`tests` is not a map of counts by rule: {e}"))?;
        Ok(Self { tests })
    }

    /// The file's text, which sorts tests and rules by name.
    #[must_use]
    pub fn text(&self) -> String {
        let value = serde_json::json!({ "tests": self.tests });
        let mut text = serde_json::to_string_pretty(&value).unwrap_or_default();
        text.push('\n');
        text
    }

    /// Writes the list to `data/client/test-faults/` (or the path [`PATH_VARIABLE`] names).
    ///
    /// # Errors
    ///
    /// When a file cannot be written or an empty bucket file cannot be removed.
    pub fn write(&self) -> Result<(), String> {
        self.write_to(&path())
    }

    /// Writes the list to `path`: a single JSON file when `path` ends in `.json` or is an
    /// existing regular file, otherwise one `<variant>.json` file per variant bucket in `path`,
    /// removing bucket files whose entries all dropped to zero.
    ///
    /// # Errors
    ///
    /// When the directory or any file cannot be written or removed.
    pub fn write_to(&self, path: &Path) -> Result<(), String> {
        if path.extension().and_then(|e| e.to_str()) == Some("json") || path.is_file() {
            return std::fs::write(path, self.text())
                .map_err(|e| format!("{}: {e}", path.display()));
        }
        std::fs::create_dir_all(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut grouped: BTreeMap<String, BTreeMap<String, Counts>> = BTreeMap::new();
        for (name, entry) in &self.tests {
            grouped
                .entry(bucket(name))
                .or_default()
                .insert(name.clone(), entry.clone());
        }
        for (name, tests) in &grouped {
            let file = path.join(format!("{name}.json"));
            let content = Self {
                tests: tests.clone(),
            }
            .text();
            if std::fs::read_to_string(&file).ok().as_deref() != Some(content.as_str()) {
                std::fs::write(&file, content).map_err(|e| format!("{}: {e}", file.display()))?;
            }
        }
        for entry in std::fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))? {
            let file = entry
                .map_err(|e| format!("{}: {e}", path.display()))?
                .path();
            if file.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if !grouped.contains_key(stem) {
                std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            }
        }
        Ok(())
    }

    /// How the faults of `outcomes` compare with the list. A test that could not run is left
    /// out. When `every_test` is true the outcomes are all the tests, so an entry for a test
    /// that did not run is too high; otherwise only the tests that ran are held to their
    /// entries. `update` is the command that lowers an entry.
    #[must_use]
    pub fn compare(&self, outcomes: &[Outcome], every_test: bool, update: &str) -> Comparison {
        let mut comparison = Comparison::default();
        let no_entry = Counts::new();
        for outcome in outcomes.iter().filter(|o| o.error.is_none()) {
            let name = outcome.test.name();
            let found = counts(&outcome.faults);
            let entry = self.tests.get(&name).unwrap_or(&no_entry);
            for (rule, &n) in &found {
                match entry.get(rule) {
                    None => comparison.over.push((
                        name.clone(),
                        format!("{name} has {n} `{rule}` faults, and none are listed"),
                    )),
                    Some(&listed) if n > listed => comparison.over.push((
                        name.clone(),
                        format!(
                            "{name} has {n} `{rule}` faults, over the {listed} listed in \
                             data/client/test-faults/"
                        ),
                    )),
                    Some(_) => {}
                }
            }
            for (rule, &listed) in entry {
                let n = found.get(rule).copied().unwrap_or(0);
                if n < listed {
                    comparison.high.push((
                        name.clone(),
                        format!(
                            "{name} has {n} `{rule}` faults, under the {listed} listed; \
                             lower the entry with `{update}`"
                        ),
                    ));
                }
            }
        }
        if every_test {
            let variant = outcomes
                .first()
                .map_or((Locale::default(), FontScale::Normal), |o| {
                    (o.test.locale, o.test.font_scale)
                });
            for (name, entry) in &self.tests {
                if test_variant(name) == variant && !outcomes.iter().any(|o| o.test.name() == *name)
                {
                    comparison.high.push((
                        name.clone(),
                        format!(
                            "{name} is listed with {} faults but is not a test; remove the \
                             entry with `{update}`",
                            entry.values().sum::<usize>()
                        ),
                    ));
                }
            }
        }
        comparison
    }

    /// The faults of `outcome` that the list does not allow: for each rule, those after the
    /// first as many as are listed.
    #[must_use]
    pub fn excess(&self, outcome: &Outcome) -> Vec<Fault> {
        let mut allowed = self
            .tests
            .get(&outcome.test.name())
            .cloned()
            .unwrap_or_default();
        outcome
            .faults
            .iter()
            .filter(|fault| match allowed.get_mut(fault.rule.word()) {
                Some(left) if *left > 0 => {
                    *left -= 1;
                    false
                }
                _ => true,
            })
            .cloned()
            .collect()
    }

    /// Lowers every entry that is too high to what `outcomes` found, and removes those that
    /// reach zero (and, when `every_test`, those of tests that do not exist). With `raise` it
    /// also raises an entry that is too low and adds a fault that is not listed.
    pub fn update(&mut self, outcomes: &[Outcome], every_test: bool, raise: bool) -> Changes {
        let mut changes = Changes::default();
        for outcome in outcomes.iter().filter(|o| o.error.is_none()) {
            let name = outcome.test.name();
            let found = counts(&outcome.faults);
            let mut entry = self.tests.remove(&name).unwrap_or_default();
            for (rule, &n) in &found {
                match entry.get(rule).copied() {
                    None if raise => {
                        entry.insert(rule.clone(), n);
                        changes.added += 1;
                    }
                    Some(listed) if n > listed && raise => {
                        entry.insert(rule.clone(), n);
                        changes.raised += 1;
                    }
                    Some(listed) if n < listed => {
                        entry.insert(rule.clone(), n);
                        changes.lowered += 1;
                    }
                    _ => {}
                }
            }
            let gone: Vec<String> = entry
                .keys()
                .filter(|rule| !found.contains_key(*rule))
                .cloned()
                .collect();
            for rule in gone {
                entry.remove(&rule);
                changes.removed += 1;
            }
            if !entry.is_empty() {
                self.tests.insert(name, entry);
            }
        }
        if every_test {
            let variant = outcomes
                .first()
                .map_or((Locale::default(), FontScale::Normal), |o| {
                    (o.test.locale, o.test.font_scale)
                });
            let ran: Vec<String> = outcomes.iter().map(|o| o.test.name()).collect();
            let before = self.tests.len();
            self.tests
                .retain(|name, _| test_variant(name) != variant || ran.contains(name));
            changes.removed += before - self.tests.len();
        }
        changes
    }

    /// How many tests have a listed fault, and the rules with the most listed faults, most
    /// first, at most `most` of them.
    #[must_use]
    pub fn summary(&self, most: usize) -> (usize, Vec<(String, usize)>) {
        let mut by_rule = Counts::new();
        for entry in self.tests.values() {
            for (rule, n) in entry {
                *by_rule.entry(rule.clone()).or_default() += n;
            }
        }
        let mut rules: Vec<(String, usize)> = by_rule.into_iter().collect();
        rules.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        rules.truncate(most);
        (self.tests.len(), rules)
    }
}
