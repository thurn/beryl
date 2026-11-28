//! The machine and provider labels that constrain where a ticket can run, and the tier and
//! effort labels that choose the model it runs on. Each kind is inherited separately: a ticket
//! takes it from its own labels or else from its nearest ancestor that has one.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pins {
    pub machine: Option<String>,
    pub provider: Option<String>,
}

impl Pins {
    pub fn admits_machine(&self, machine: &str) -> bool {
        self.machine
            .as_deref()
            .is_none_or(|pin| pin.eq_ignore_ascii_case(machine))
    }

    pub fn admits_provider(&self, provider: &str) -> bool {
        self.provider
            .as_deref()
            .is_none_or(|pin| pin.eq_ignore_ascii_case(provider))
    }

    /// Whether the ticket is pinned to `provider` itself, not merely admitted by having no pin.
    pub fn pinned_to_provider(&self, provider: &str) -> bool {
        self.provider
            .as_deref()
            .is_some_and(|pin| pin.eq_ignore_ascii_case(provider))
    }
}

/// A ticket's `tier:` and `effort:` labels, which choose the model a worker runs it on and the
/// reasoning effort it uses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelLabels {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

impl ModelLabels {
    pub fn is_empty(&self) -> bool {
        self.tier.is_none() && self.effort.is_none()
    }

    /// Reads the first nonempty label of each kind, in the ticket's label order.
    pub fn from_labels(labels: &[String]) -> Self {
        Self {
            tier: first_value(labels, "tier:"),
            effort: first_value(labels, "effort:"),
        }
    }

    /// Adds a `tier:` or `effort:` label to `labels` for each kind that `labels` lacks and
    /// `self` has, so that code reading a ticket's labels sees the inherited values.
    pub fn add_missing_to(&self, labels: &mut Vec<String>) {
        for (prefix, value) in [("tier:", &self.tier), ("effort:", &self.effort)] {
            if let Some(value) = value
                && first_value(labels, prefix).is_none()
            {
                labels.push(format!("{prefix}{value}"));
            }
        }
    }
}

fn first_value(labels: &[String], prefix: &str) -> Option<String> {
    labels
        .iter()
        .filter_map(|label| label.strip_prefix(prefix))
        .find(|name| !name.is_empty())
        .map(str::to_owned)
}

/// The label for a particular machine, using case-insensitive hostnames.
pub fn machine_label(name: &str) -> String {
    format!("machine:{}", name.to_ascii_lowercase())
}

/// Reads the first nonempty pin of each kind, in the ticket's label order.
pub fn from_labels(labels: &[String]) -> Pins {
    Pins {
        machine: first_value(labels, "machine:"),
        provider: first_value(labels, "provider:"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_and_provider_pins_are_independent() {
        let labels = [
            "needs:person",
            "provider:",
            "provider:codex",
            "machine:host",
            "machine:other",
        ]
        .map(str::to_owned);
        assert_eq!(
            from_labels(&labels),
            Pins {
                machine: Some("host".to_owned()),
                provider: Some("codex".to_owned())
            }
        );
        assert_eq!(from_labels(&["tier:opus".to_owned()]), Pins::default());
    }

    #[test]
    fn inherited_model_labels_fill_only_the_missing_kinds() {
        let inherited = ModelLabels {
            tier: Some("opus".to_owned()),
            effort: Some("medium".to_owned()),
        };
        let mut labels = vec!["tier:light".to_owned()];
        inherited.add_missing_to(&mut labels);
        assert_eq!(labels, ["tier:light", "effort:medium"]);
        assert_eq!(
            ModelLabels::from_labels(&labels),
            ModelLabels {
                tier: Some("light".to_owned()),
                effort: Some("medium".to_owned()),
            }
        );
    }
}
