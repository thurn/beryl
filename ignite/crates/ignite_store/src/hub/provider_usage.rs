//! The fleet's newest usage sample per provider and plan window, and the monthly dollar window
//! the hub derives for each provider with a budget.

use std::collections::BTreeMap;

use rusqlite::{Connection, params};

use ignite_core::fleet::{FleetSettings, ProviderSample};
use ignite_core::ids::MachineId;
use ignite_core::plan_usage::{Hold, MONTHLY_LABEL, hold, is_monthly};
use ignite_core::time::Timestamp;

use super::rows;
use crate::{Result, StoreError};

/// Keeps the newest reading from any machine. A limit end takes precedence over a
/// utilization reading at the same millisecond, so the end can supply a missing reset.
pub fn record(conn: &Connection, sample: &ProviderSample) -> Result<()> {
    conn.execute(
        "INSERT INTO provider_usage (provider, at, machine, status, label, percent_used, resets_at, note) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
         ON CONFLICT(provider, (label IS NULL), coalesce(label, '')) DO UPDATE SET \
           at = excluded.at, machine = excluded.machine, status = excluded.status, \
           percent_used = excluded.percent_used, resets_at = excluded.resets_at, note = excluded.note \
         WHERE excluded.at > provider_usage.at OR
           (excluded.at = provider_usage.at AND excluded.status = 'limit'
             AND provider_usage.status != 'limit')",
        params![
            sample.provider, sample.at.to_string(), sample.machine.as_str(), sample.status,
            sample.label, sample.percent_used, sample.resets_at, sample.note,
        ],
    )?;
    Ok(())
}

pub fn latest(conn: &Connection) -> Result<Vec<ProviderSample>> {
    let mut statement = conn.prepare(
        "SELECT provider, at, machine, status, label, percent_used, resets_at, note \
         FROM provider_usage ORDER BY provider, label NULLS LAST",
    )?;
    statement
        .query_map([], |row| {
            Ok(rows::ProviderUsage {
                provider: row.get(0)?,
                at: row.get(1)?,
                machine: row.get(2)?,
                status: row.get(3)?,
                label: row.get(4)?,
                percent_used: row.get(5)?,
                resets_at: row.get(6)?,
                note: row.get(7)?,
            })
        })?
        .map(|row| {
            let row = row?;
            Ok(ProviderSample {
                provider: row.provider,
                at: Timestamp::parse(&row.at)
                    .map_err(|error| StoreError::Invalid(error.to_string()))?,
                machine: MachineId::new(row.machine)
                    .map_err(|error| StoreError::Invalid(error.to_string()))?,
                status: row.status,
                label: row.label,
                percent_used: row.percent_used,
                resets_at: row.resets_at,
                note: row.note,
            })
        })
        .collect()
}

/// The metrics source under which daemons post each CLI turn's cost (the daemon's
/// `clid_health::TURN_SOURCE`). Each row names its provider as `app` and its cost as
/// `cost_usd`.
const TURN_SOURCE: &str = "cli_turn";

/// The machine named on a monthly window, which the hub computes rather than any machine
/// reporting it.
const HUB_MACHINE: &str = "hub";

/// One sample per provider with a monthly dollar budget: what its CLI turns have cost since
/// midnight UTC on the first of `now`'s month, as a percentage of the budget, resetting on the
/// first of the next month. The sum counts each turn once, by when the hub received its row, so
/// a turn posted late after a month ends counts in the new month.
///
/// A provider with no budget costs nothing here, so the query runs only for providers that
/// have one.
pub fn monthly(
    conn: &Connection,
    settings: &FleetSettings,
    now: Timestamp,
) -> Result<Vec<ProviderSample>> {
    let budgets: Vec<_> = settings
        .providers
        .iter()
        .filter(|(_, setting)| setting.monthly_dollars > 0)
        .collect();
    if budgets.is_empty() {
        return Ok(Vec::new());
    }
    let start = now.month_start().to_string();
    let mut spent = conn.prepare_cached(
        "SELECT COALESCE(SUM(json_extract(data, '$.cost_usd')), 0.0) FROM metrics \
         WHERE source = ?1 AND at >= ?2 AND json_extract(data, '$.app') = ?3",
    )?;
    let machine = MachineId::new(HUB_MACHINE).map_err(|e| StoreError::Invalid(e.to_string()))?;
    budgets
        .into_iter()
        .map(|(provider, setting)| {
            let dollars: f64 =
                spent.query_row(params![TURN_SOURCE, start, provider], |row| row.get(0))?;
            let budget = f64::from(setting.monthly_dollars);
            Ok(ProviderSample {
                provider: provider.clone(),
                at: now,
                machine: machine.clone(),
                status: "ok".to_owned(),
                label: Some(MONTHLY_LABEL.to_owned()),
                percent_used: Some(dollars / budget * 100.0),
                resets_at: Some(now.next_month_start().to_string()),
                note: Some(format!("${dollars:.2} of ${}", setting.monthly_dollars)),
            })
        })
        .collect()
}

/// The windows that still hold hand-offs, grouped by provider: the newest sample of each plan
/// window, and each provider's monthly dollar window.
pub fn held(
    conn: &Connection,
    settings: &FleetSettings,
    now: Timestamp,
) -> Result<BTreeMap<String, Vec<Hold>>> {
    let mut holds = BTreeMap::<String, Vec<Hold>>::new();
    let mut samples = latest(conn)?;
    samples.extend(monthly(conn, settings, now)?);
    for sample in samples {
        let setting = settings.provider(&sample.provider);
        // Continuing past the threshold leaves a plan's own limit to stop the provider. Nothing
        // stops a dollar budget but this hold, so the switch does not apply to it.
        let budget = sample.label.as_deref().is_some_and(is_monthly);
        if setting.ignore_usage_threshold && sample.status != "limit" && !budget {
            continue;
        }
        if let Some(label) = sample.label.as_deref()
            && let Some(held) = hold(
                label,
                sample.percent_used,
                sample.resets_at.as_deref(),
                setting.stop_percent_for(label),
                now,
            )
        {
            holds.entry(sample.provider).or_default().push(held);
        }
    }
    Ok(holds)
}

/// The providers that can start a worker on an unpinned ticket now: switched on, with a positive
/// share, and with no hold on a window that counts every model. A provider at share zero takes
/// only tickets pinned to it, so when this set is empty no regression or justiciar ticket gets a
/// worker however many machines report. On 2026-12-08 every provider stood at share zero for ten
/// hours while a regression held `master` back, and nothing on the dashboard said so.
pub fn taking_work(
    conn: &Connection,
    settings: &FleetSettings,
    now: Timestamp,
) -> Result<std::collections::BTreeSet<String>> {
    let holds = held(conn, settings, now)?;
    Ok(settings
        .providers
        .iter()
        .filter(|(name, setting)| {
            setting.takes_ticket(false)
                && !holds
                    .get(name.as_str())
                    .is_some_and(|holds| holds.iter().any(|hold| hold.family.is_none()))
        })
        .map(|(name, _)| name.clone())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::open_in_memory;
    use ignite_core::fleet::ProviderSetting;

    #[test]
    fn holds_use_the_newest_fleet_sample_for_each_provider_and_window() {
        let conn = open_in_memory().unwrap();
        let first = Timestamp::EPOCH;
        let then = first.plus_seconds(1.0);
        let reset = then.plus_seconds(1.0);
        let mut settings = FleetSettings::default();
        settings.providers.insert(
            "claude".to_owned(),
            ProviderSetting {
                stop_percent: 90,
                ..ProviderSetting::default()
            },
        );

        let claude = ProviderSample {
            provider: "claude".to_owned(),
            at: first,
            machine: "m-1".parse().unwrap(),
            status: "ok".to_owned(),
            label: Some("Weekly · Sonnet".to_owned()),
            percent_used: Some(90.0),
            resets_at: Some(reset.to_string()),
            note: None,
        };
        record(&conn, &claude).unwrap();
        let codex = ProviderSample {
            provider: "codex".to_owned(),
            ..claude.clone()
        };
        record(&conn, &codex).unwrap();
        let no_windows = ProviderSample {
            at: then,
            label: None,
            percent_used: None,
            resets_at: None,
            ..claude.clone()
        };
        record(&conn, &no_windows).unwrap();
        record(&conn, &no_windows).unwrap();
        assert_eq!(
            latest(&conn).unwrap(),
            [claude.clone(), no_windows.clone(), codex.clone()]
        );
        let holds = held(&conn, &settings, then).unwrap();
        assert!(holds["claude"][0].holds_model("claude-sonnet"));
        assert!(!holds["claude"][0].holds_model("claude-opus"));
        assert!(!holds.contains_key("codex"));
        assert!(held(&conn, &settings, reset).unwrap().is_empty());

        let lower = ProviderSample {
            at: then,
            machine: "m-2".parse().unwrap(),
            percent_used: Some(89.0),
            ..claude.clone()
        };
        record(&conn, &lower).unwrap();
        record(&conn, &claude).unwrap();
        assert_eq!(latest(&conn).unwrap(), [lower, no_windows, codex]);
        assert!(held(&conn, &settings, then).unwrap().is_empty());
    }

    #[test]
    fn a_monthly_budget_holds_at_its_dollars_until_the_month_ends() {
        let conn = open_in_memory().unwrap();
        let now = Timestamp::parse("2026-12-05T12:00:00Z").unwrap();
        let turn = |app: &str, cost: f64, at: Timestamp| {
            let row = serde_json::json!({"app": app, "turn": cost, "cost_usd": cost});
            conn.execute(
                "INSERT INTO metrics (machine, source, data, at) VALUES ('m-1', ?1, ?2, ?3)",
                params![TURN_SOURCE, row.to_string(), at.to_string()],
            )
            .unwrap();
        };
        turn("api", 120.0, now);
        // Last month's turns, another provider's and a turn with no cost count for nothing.
        turn("api", 500.0, now.month_start().plus_seconds(-1.0));
        turn("claude", 500.0, now);
        conn.execute(
            "INSERT INTO metrics (machine, source, data, at) VALUES ('m-1', ?1, ?2, ?3)",
            params![TURN_SOURCE, r#"{"app":"api","turn":9}"#, now.to_string()],
        )
        .unwrap();
        let mut settings = FleetSettings::default();
        let mut api = ProviderSetting {
            share: 10,
            stop_percent: 50,
            ignore_usage_threshold: true,
            monthly_dollars: 200,
            ..ProviderSetting::default()
        };
        settings.providers.insert("api".to_owned(), api);
        settings
            .providers
            .insert("claude".to_owned(), ProviderSetting::default());

        let samples = monthly(&conn, &settings, now).unwrap();
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].provider, "api");
        assert_eq!(samples[0].label.as_deref(), Some(MONTHLY_LABEL));
        assert_eq!(samples[0].percent_used, Some(60.0));
        assert_eq!(samples[0].note.as_deref(), Some("$120.00 of $200"));
        assert_eq!(
            samples[0].resets_at.as_deref(),
            Some("2027-01-01T00:00:00.000Z")
        );
        // 60% is past the weekly stop percentage but short of the budget.
        assert!(held(&conn, &settings, now).unwrap().is_empty());

        turn("api", 80.0, now);
        let holds = held(&conn, &settings, now).unwrap();
        assert_eq!(holds["api"][0].label, MONTHLY_LABEL);
        assert!(holds["api"][0].holds_model("claude-opus-5-5"));
        // The next month starts from nothing.
        assert!(
            held(&conn, &settings, now.next_month_start())
                .unwrap()
                .is_empty()
        );

        api.monthly_dollars = 0;
        settings.providers.insert("api".to_owned(), api);
        assert!(monthly(&conn, &settings, now).unwrap().is_empty());
    }

    #[test]
    fn the_five_hour_window_holds_at_its_own_percentage() {
        let conn = open_in_memory().unwrap();
        let now = Timestamp::EPOCH;
        let mut settings = FleetSettings::default();
        let mut gemini = ProviderSetting {
            stop_percent: 80,
            five_hour_stop_percent: Some(90),
            ..ProviderSetting::default()
        };
        settings.providers.insert("gemini".to_owned(), gemini);
        for label in ["5-hour", "Weekly · all models"] {
            record(
                &conn,
                &ProviderSample {
                    provider: "gemini".to_owned(),
                    at: now,
                    machine: "m-1".parse().unwrap(),
                    status: "ok".to_owned(),
                    label: Some(label.to_owned()),
                    percent_used: Some(85.0),
                    resets_at: None,
                    note: None,
                },
            )
            .unwrap();
        }
        let labels = |settings: &FleetSettings| {
            held(&conn, settings, now)
                .unwrap()
                .remove("gemini")
                .unwrap_or_default()
                .into_iter()
                .map(|hold| hold.label)
                .collect::<Vec<_>>()
        };
        // 85% is past the weekly 80% but short of the 5-hour 90%.
        assert_eq!(labels(&settings), ["Weekly · all models"]);

        // Settings saved before the 5-hour window had its own percentage use the weekly one.
        gemini.five_hour_stop_percent = None;
        settings.providers.insert("gemini".to_owned(), gemini);
        assert_eq!(labels(&settings), ["5-hour", "Weekly · all models"]);
    }
}
