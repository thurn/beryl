//! The strip at the top of the home page that shows how much of its plan each provider has used:
//! the provider's icon, a donut filled to its fullest window's percentage, and on hover a card
//! with every window, the same rows as the Fleet page's "Plan usage".
#![allow(clippy::format_collect)]

use std::collections::BTreeSet;

use rusqlite::Connection;

use ignite_core::fleet::{FleetSettings, ProviderSample};
use ignite_core::plan_usage::{is_monthly, parse_resets_at};
use ignite_core::time::Timestamp;
use ignite_store::hub::provider_usage;

use super::components::{self as c, Tone, esc};
use super::data::ReadError;
use super::fleet_providers::usage_row;

/// The share of a window's stop percentage at which its donut turns amber.
const WARN_FRACTION: f64 = 0.8;

/// The strip, or nothing when no provider is configured or has reported usage.
pub(super) fn strip(
    conn: &Connection,
    root: &str,
    settings: &FleetSettings,
    now: Timestamp,
) -> Result<String, ReadError> {
    let mut usage = provider_usage::latest(conn)?;
    usage.extend(provider_usage::monthly(conn, settings, now)?);
    let holds = provider_usage::held(conn, settings, now)?;
    let names: BTreeSet<&str> = settings
        .providers
        .iter()
        .filter(|(_, setting)| setting.enabled)
        .map(|(name, _)| name.as_str())
        .chain(usage.iter().map(|sample| sample.provider.as_str()))
        .collect();
    if names.is_empty() {
        return Ok(String::new());
    }
    let mut templates = String::new();
    let items: String = names
        .into_iter()
        .map(|name| {
            let setting = settings.provider(name);
            let samples: Vec<&ProviderSample> = usage
                .iter()
                .filter(|sample| sample.provider == name && sample.label.is_some())
                .collect();
            let held = holds.get(name).is_some_and(|holds| !holds.is_empty());
            let fullest = samples
                .iter()
                .filter_map(|sample| current_percent(sample, now))
                .fold(None, |most: Option<f64>, used| {
                    Some(most.map_or(used, |most| most.max(used)))
                });
            // How near the nearest window is to the percentage that stops dispatch to it.
            let nearest_stop = samples
                .iter()
                .filter_map(|sample| {
                    let label = sample.label.as_deref()?;
                    let stop = f64::from(setting.stop_percent_for(label));
                    Some(current_percent(sample, now)? / stop.max(1.0))
                })
                .fold(0.0, f64::max);
            let tone = if !setting.enabled {
                Tone::Muted
            } else if held || nearest_stop >= 1.0 {
                Tone::Red
            } else if nearest_stop >= WARN_FRACTION {
                Tone::Amber
            } else {
                Tone::Green
            };
            let template = format!("quota-{}", esc(name));
            templates.push_str(&c::template(
                &template,
                &card(name, setting.enabled, held, &samples, settings),
            ));
            let label = fullest.map_or_else(|| "–".to_owned(), |used| format!("{used:.0}%"));
            let off = if setting.enabled { "" } else { " c-quota-off" };
            format!(
                "<a class=\"c-quota c-tone-{tone}{off}\" href=\"{root}fleet#providers\" \
                 data-hovercard=\"{template}\" aria-label=\"{name}: {label} of plan used\">\
                 {icon}<span class=\"c-quota-name\">{name}</span>{donut}\
                 <span class=\"c-quota-percent\">{label}</span></a>",
                tone = tone.name(),
                root = esc(root),
                name = esc(name),
                icon = icon(name),
                donut = donut(fullest.unwrap_or(0.0)),
            )
        })
        .collect();
    Ok(format!(
        "<nav class=\"c-quota-strip\" aria-label=\"Provider plan usage\">{items}</nav>{templates}"
    ))
}

/// A window's percentage used, or 0 once the window has reset since it was sampled. `None` when
/// the provider reported no percentage.
fn current_percent(sample: &ProviderSample, now: Timestamp) -> Option<f64> {
    let used = sample.percent_used.filter(|used| used.is_finite())?;
    let reset = sample
        .resets_at
        .as_deref()
        .and_then(parse_resets_at)
        .is_some_and(|at| at <= now);
    Some(if reset { 0.0 } else { used.clamp(0.0, 100.0) })
}

/// The hovercard: the provider's name, whether it is held, and a meter for each window.
fn card(
    name: &str,
    enabled: bool,
    held: bool,
    samples: &[&ProviderSample],
    settings: &FleetSettings,
) -> String {
    let setting = settings.provider(name);
    let state = if !enabled {
        "Off"
    } else if held {
        "Held at its usage limit"
    } else {
        "Taking work"
    };
    let rows: Vec<String> = samples
        .iter()
        .filter_map(|sample| {
            let label = sample.label.as_deref()?;
            let stop = (!setting.ignore_usage_threshold || is_monthly(label))
                .then(|| setting.stop_percent_for(label));
            usage_row(sample, stop)
        })
        .collect();
    let body = if rows.is_empty() {
        c::muted("No usage reported")
    } else {
        c::rows(rows)
    };
    format!(
        "<div class=\"c-quota-card\"><p class=\"c-hovercard-title\">{}</p>\
         <p class=\"c-hovercard-meta\">{state}</p>{body}</div>",
        esc(name)
    )
}

/// A ring whose arc covers `percent` of it, drawn in the item's tone.
fn donut(percent: f64) -> String {
    // A circle of radius 100/2π has a circumference of 100, so the dash length is the percentage.
    format!(
        "<svg class=\"c-quota-donut\" viewBox=\"0 0 36 36\" aria-hidden=\"true\">\
         <circle class=\"c-quota-track\" cx=\"18\" cy=\"18\" r=\"15.9155\"/>\
         <circle class=\"c-quota-arc\" cx=\"18\" cy=\"18\" r=\"15.9155\" \
         stroke-dasharray=\"{percent:.1} 100\"/></svg>"
    )
}

/// The provider's icon, chosen from the CLI's name. The marks are from Simple Icons
/// (simpleicons.org, CC0). A provider with no known mark shows its initial.
fn icon(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let (color, path) = if lower.contains("gemini") {
        ("#8e75b2", GEMINI)
    } else if lower.contains("claude") {
        ("#d97757", CLAUDE_CODE)
    } else if lower.contains("codex") || lower.contains("openai") || lower.contains("gpt") {
        ("currentColor", OPENAI)
    } else {
        let initial: String = name
            .chars()
            .next()
            .map(|first| first.to_uppercase().collect())
            .unwrap_or_default();
        return format!(
            "<span class=\"c-quota-icon c-quota-initial\" aria-hidden=\"true\">{}</span>",
            esc(&initial)
        );
    };
    format!(
        "<svg class=\"c-quota-icon\" viewBox=\"0 0 24 24\" fill=\"{color}\" aria-hidden=\"true\">\
         <path d=\"{path}\"/></svg>"
    )
}

const CLAUDE_CODE: &str = "M21 10.5h3v3h-3v3h-1.5v3H18v-3h-1.5v3H15v-3H9v3H7.5v-3H6v3H4.5v-3H3v-3H0v-3h3v-6h18Zm-15 0h1.5v-3H6Zm10.5 0H18v-3h-1.5z";

const GEMINI: &str = "M11.04 19.32Q12 21.51 12 24q0-2.49.93-4.68.96-2.19 2.58-3.81t3.81-2.55Q21.51 12 24 12q-2.49 0-4.68-.93a12.3 12.3 0 0 1-3.81-2.58 12.3 12.3 0 0 1-2.58-3.81Q12 2.49 12 0q0 2.49-.96 4.68-.93 2.19-2.55 3.81a12.3 12.3 0 0 1-3.81 2.58Q2.49 12 0 12q2.49 0 4.68.96 2.19.93 3.81 2.55t2.55 3.81";

const OPENAI: &str = "M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z";
