//! Machine and provider pins on ticket cards, and the pins, the tier and effort labels and the
//! capabilities the ticket needs in ticket properties. A value the ticket inherits from an
//! ancestor is marked "inherited".

use ignite_core::pins::{ModelLabels, Pins, from_labels};
use ignite_store::Result;
use ignite_store::hub::{fleet, fleet_settings, pins};
use rusqlite::Connection;

use super::components::{self as c, Tone, esc};
use super::edit;

pub(super) fn chips(pins: &Pins) -> String {
    pins.machine
        .iter()
        .chain(pins.provider.iter())
        .map(|name| c::chip(name, Tone::Neutral, None))
        .collect()
}

pub(super) fn properties(
    conn: &Connection,
    id: &str,
    labels: &[String],
    editable: bool,
) -> Result<[(String, String); 4]> {
    let own = from_labels(labels);
    let effective = pins::of(conn, id)?;
    let own_model = ModelLabels::from_labels(labels);
    let model = pins::model_labels(conn, id)?;
    let (machines, providers) = if editable {
        let machines = fleet::machines(conn)?
            .into_iter()
            .map(|machine| machine.name)
            .collect();
        let providers = fleet_settings::settings(conn)?
            .providers
            .into_keys()
            .collect();
        (Some(machines), Some(providers))
    } else {
        (None, None)
    };
    Ok([
        property(
            "machine",
            "Machine",
            labels,
            own.machine.as_deref(),
            effective.machine.as_deref(),
            machines,
        ),
        property(
            "provider",
            "Provider",
            labels,
            own.provider.as_deref(),
            effective.provider.as_deref(),
            providers,
        ),
        property(
            "tier",
            "Tier",
            labels,
            own_model.tier.as_deref(),
            model.tier.as_deref(),
            None,
        ),
        property(
            "effort",
            "Effort",
            labels,
            own_model.effort.as_deref(),
            model.effort.as_deref(),
            None,
        ),
    ])
}

/// The "Needs" property: each capability the ticket needs and where the need comes from (its
/// own label, an ancestor's, or a file it names), as dispatch works them out.
pub(super) fn needs(conn: &Connection, id: &str) -> Result<(String, String)> {
    let needs = match id.parse() {
        Ok(id) => crate::routes::dispatch::ticket_needs(conn, &id)?,
        Err(_) => Vec::new(),
    };
    let view = if needs.is_empty() {
        c::muted("None")
    } else {
        needs
            .iter()
            .map(|need| {
                format!(
                    r#"<span data-need="{}">{} {}</span>"#,
                    esc(need.capability.as_str()),
                    esc(need.capability.as_str()),
                    c::muted(&esc(&need.source.to_string()))
                )
            })
            .collect::<Vec<_>>()
            .join("<br>")
    };
    Ok(("Needs".to_owned(), view))
}

fn property(
    field: &str,
    label: &str,
    labels: &[String],
    own: Option<&str>,
    effective: Option<&str>,
    choices: Option<Vec<String>>,
) -> (String, String) {
    let mut view = effective.map_or_else(|| c::muted("None"), esc);
    if effective.is_some() && own.is_none() {
        view.push_str(" <span class=\"c-muted\">inherited</span>");
    }
    if let Some(mut names) = choices {
        if let Some(own) = own {
            // A saved pin can outlive a fleet entry. Keep the current value selectable.
            names.retain(|name| !name.eq_ignore_ascii_case(own));
            names.push(own.to_owned());
        }
        names.sort_unstable();
        names.dedup();
        let prefix = format!("{field}:");
        let existing: Vec<&str> = labels
            .iter()
            .filter(|name| name.starts_with(&prefix))
            .map(String::as_str)
            .collect();
        let raw = own
            .map(|name| format!("{prefix}{name}"))
            .unwrap_or_default();
        let mut options = vec![(String::new(), "None".to_owned())];
        options.extend(
            names
                .into_iter()
                .map(|name| (format!("{prefix}{name}"), name)),
        );
        view = edit::choice_property(field, label, &view, &raw, &options, &existing);
    }
    (label.to_owned(), view)
}
