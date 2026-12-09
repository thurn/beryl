//! Hands the start screen's report list the receipts the uploader has kept for bug reports.
//! The uploader keeps one when the Worker accepts a report or refuses it for good, on its own
//! thread, so the app compares a counter each frame and reads the receipts folder only when
//! the counter has moved.

use app_client::Input;
use app_screens::screens::start::ReportReceipt;
use vellum_telemetry::{Receipt, ReceiptStatus, Telemetry};

/// The receipts to show now, oldest first, when they differ from `shown`, the counter value
/// they were last read at (`None` before the first read). The first read always answers, so
/// that receipts kept by an earlier run are listed, but only when there are any.
pub(super) fn due(telemetry: &Telemetry, shown: &mut Option<u64>) -> Option<Input> {
    let kept = telemetry.receipts_kept();
    if *shown == Some(kept) {
        return None;
    }
    let first = shown.is_none();
    *shown = Some(kept);
    let receipts: Vec<ReportReceipt> = vellum_telemetry::receipts(telemetry.data())
        .iter()
        .map(listed)
        .collect();
    (!(first && receipts.is_empty())).then_some(Input::ReportReceipts(receipts))
}

fn listed(receipt: &Receipt) -> ReportReceipt {
    ReportReceipt {
        when: utc(receipt.accepted_unix_ms),
        worker_id: receipt.id.clone(),
        accepted: receipt.status == ReceiptStatus::Accepted,
    }
}

/// `unix_ms` as `YYYY-MM-DD HH:MM` in UTC, by the proleptic Gregorian calendar.
pub(super) fn utc(unix_ms: u64) -> String {
    let seconds = unix_ms / 1000;
    let (days, of_day) = (seconds / 86_400, seconds % 86_400);
    // Days since 1970-01-01 to a civil date, counting years from March so the leap day falls
    // last in its year.
    let shifted = i64::try_from(days).unwrap_or(0) + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        of_day / 3600,
        of_day % 3600 / 60
    )
}

#[cfg(test)]
mod tests {
    use super::utc;

    #[test]
    fn times_print_as_utc_dates() {
        assert_eq!(utc(0), "1970-01-01 00:00");
        assert_eq!(utc(1_709_210_096_000), "2024-02-29 12:34");
        assert_eq!(utc(1_796_657_580_000), "2026-12-07 15:33");
    }
}
