//! The spool's cap: over it, analytics and replays are dropped first, then crash reports, and
//! bug reports last, oldest first within each.

use vellum_telemetry::{Caps, Headers, Kind, Spool};

use crate::harness::data_dir;

#[test]
fn over_the_cap_analytics_go_before_crash_reports_before_bug_reports() {
    let data = data_dir();
    let spool = Spool::new(
        &data.0,
        Caps {
            bytes: u64::MAX,
            files: 3,
        },
    );
    let kinds = |spool: &Spool| {
        let mut entries = spool.entries();
        entries.sort_by_key(|e| e.unix_ms);
        entries
            .iter()
            .map(|e| (e.kind, e.unix_ms))
            .collect::<Vec<_>>()
    };
    let write = |kind, at| spool.write(kind, at, &Headers::new(), b"body").unwrap();
    write(Kind::Analytics, 1);
    write(Kind::Envelope, 2);
    write(Kind::Bundle, 3);
    write(Kind::Replay, 4);
    assert_eq!(
        kinds(&spool),
        [(Kind::Envelope, 2), (Kind::Bundle, 3), (Kind::Replay, 4)]
    );
    write(Kind::Minidump, 5);
    assert_eq!(
        kinds(&spool),
        [(Kind::Envelope, 2), (Kind::Bundle, 3), (Kind::Minidump, 5)]
    );
    write(Kind::Bundle, 6);
    assert_eq!(
        kinds(&spool),
        [(Kind::Bundle, 3), (Kind::Minidump, 5), (Kind::Bundle, 6)]
    );
    write(Kind::Bundle, 7);
    write(Kind::Bundle, 8);
    assert_eq!(
        kinds(&spool),
        [(Kind::Bundle, 6), (Kind::Bundle, 7), (Kind::Bundle, 8)]
    );
}

#[test]
fn the_byte_cap_drops_the_oldest_analytics_first() {
    let data = data_dir();
    let spool = Spool::new(
        &data.0,
        Caps {
            bytes: 90,
            files: 100,
        },
    );
    // Each item is 33 bytes: the header line `{}\n` and 30 bytes of body.
    let body = [b'x'; 30];
    spool
        .write(Kind::Envelope, 1, &Headers::new(), &body)
        .unwrap();
    spool
        .write(Kind::Analytics, 2, &Headers::new(), &body)
        .unwrap();
    spool
        .write(Kind::Analytics, 3, &Headers::new(), &body)
        .unwrap();
    let left: Vec<_> = spool
        .entries()
        .iter()
        .map(|e| (e.kind, e.unix_ms))
        .collect();
    assert_eq!(left, [(Kind::Envelope, 1), (Kind::Analytics, 3)]);
}
