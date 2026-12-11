//! Which tickets are product work, by the scenario's `[classify]` rules.
//!
//! A ticket is product work when none of its labels is in `not_product_labels` or starts with
//! one of `not_product_label_prefixes`, and at least one of its landed commits both has a
//! Conventional Commits type outside `not_product_subjects` and changes a product file: a path
//! under one of `product_paths` that is not in `not_product_paths` and does not match
//! `test_path_regex`.
//!
//! Assumption: a landed commit the checkout's history does not hold (it was rewritten, or the
//! checkout is behind) is judged by the ticket's landed files with its subject taken as product
//! work, because the hub records the files a landing changed but not its subjects.

use crate::scenario::Classify;
use crate::snapshot::SnapshotError;

use super::pattern::Pattern;

/// One landed commit: its subject and the files it changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Landed {
    pub subject: String,
    pub files: Vec<String>,
}

pub struct Classifier<'a> {
    rules: &'a Classify,
    tests: Pattern,
}

impl<'a> Classifier<'a> {
    pub fn new(rules: &'a Classify) -> Result<Self, SnapshotError> {
        Ok(Classifier {
            rules,
            tests: Pattern::parse(&rules.test_path_regex)?,
        })
    }

    pub fn labels_allow(&self, labels: &[String]) -> bool {
        !labels.iter().any(|label| {
            self.rules.not_product_labels.contains(label)
                || self
                    .rules
                    .not_product_label_prefixes
                    .iter()
                    .any(|prefix| label.starts_with(prefix.as_str()))
        })
    }

    pub fn product_file(&self, path: &str) -> bool {
        self.rules
            .product_paths
            .iter()
            .any(|root| path.starts_with(root.as_str()))
            && !self.rules.not_product_paths.iter().any(|p| p == path)
            && !self.tests.is_match(path)
    }

    /// Whether `subject`'s Conventional Commits type (before `(`, `!` or `:`) is product work.
    pub fn product_subject(&self, subject: &str) -> bool {
        let end = subject.find(['(', '!', ':']).unwrap_or(subject.len());
        let kind = subject[..end].trim();
        !self.rules.not_product_subjects.iter().any(|s| s == kind)
    }

    /// Whether a ticket with `labels` whose landed commits are `landed` is product work.
    pub fn is_product(&self, labels: &[String], landed: &[Landed]) -> bool {
        self.labels_allow(labels)
            && landed.iter().any(|commit| {
                self.product_subject(&commit.subject)
                    && commit.files.iter().any(|f| self.product_file(f))
            })
    }
}
