//! The scrubber removes the player's home folder, user name and host name from every kind of
//! text that leaves the machine, and leaves card names alone.

use serde_json::json;
use vellum_shell::Scrubber;

const HOME: &str = "/Users/marguerite";
const USER: &str = "marguerite";
const HOST: &str = "margs-mbp.local";
const DATA: &str = "/Users/marguerite/Library/Application Support/vellum";

fn scrubber() -> Scrubber {
    Scrubber::new(HOME, USER, HOST, DATA).keeping(["Lórien Revealed", "Dimir Hogaak"])
}

/// Panics if `text` still names the home folder, the user or the host, in any case.
fn assert_clean(text: &str) {
    let lower = text.to_lowercase();
    for planted in [HOME, USER, "margs-mbp", "users%2fmarguerite"] {
        assert!(
            !lower.contains(&planted.to_lowercase()),
            "{planted:?} survived in:\n{text}"
        );
    }
}

#[test]
fn planted_paths_and_names_leave_no_trace_in_any_attachment_and_card_names_survive() {
    let machine = scrubber();

    // A journal record, as `journal.jsonl` holds it and as a JSON value.
    let mut record = json!({
        "t": "2026-12-01T10:00:00.000Z",
        "level": "info",
        "source": "bugs",
        "message": "report written",
        "data": {
            "id": "b-1",
            "path": format!("{DATA}/bugs/b-1"),
            "title": "Lórien Revealed went to the wrong zone on margs-mbp",
            "replay": format!("file://{}/replays/x.json", DATA.replace(' ', "%20")),
            "who": "marguerite",
        },
    });
    let line = serde_json::to_string(&record).unwrap();
    let scrubbed_line = machine.scrub(&line);
    assert_clean(&scrubbed_line);
    machine.scrub_json(&mut record);
    let record_text = record.to_string();
    assert_clean(&record_text);
    assert_eq!(record["data"]["path"], "bugs/b-1");
    assert_eq!(record["data"]["replay"], "file://replays/x.json");
    assert_eq!(
        record["data"]["title"],
        "Lórien Revealed went to the wrong zone on HOST"
    );
    assert_eq!(record["data"]["who"], "USER");

    // A panic's backtrace.
    let backtrace = format!(
        "   0: std::backtrace::Backtrace::force_capture\n             at {HOME}/.rustup/toolchains/stable/library/std/src/backtrace.rs:310:13\n   1: vellum_session::journal::install_panic_hook::{{{{closure}}}}\n             at {HOME}/vellum/engine/crates/vellum_session/src/journal.rs:214:25\n"
    );
    let scrubbed = machine.scrub(&backtrace);
    assert_clean(&scrubbed);
    assert!(scrubbed.contains("at ~/vellum/engine/crates/vellum_session/src/journal.rs:214:25"));

    // A bug report's markdown.
    let report = format!(
        "# Lórien Revealed\n\nPlaying Dimir Hogaak on MARGS-MBP.\n\n- `journal.jsonl`: the journal's latest records; all of it is in `{HOME}/Library/Logs/vellum/journal.jsonl`\n"
    );
    let scrubbed = machine.scrub(&report);
    assert_clean(&scrubbed);
    assert!(scrubbed.starts_with("# Lórien Revealed\n\nPlaying Dimir Hogaak on HOST."));
    assert!(scrubbed.contains("`~/Library/Logs/vellum/journal.jsonl`"));

    // A tree dump.
    let tree = format!(
        "Stage\n  Hand [seat 0]\n    Card \"Lórien Revealed\" at (120, 640)\n  Banner \"marguerite's turn\"\n  Image src=\"{DATA}/art/lorien.png\"\n"
    );
    let scrubbed = machine.scrub(&tree);
    assert_clean(&scrubbed);
    assert!(scrubbed.contains("Card \"Lórien Revealed\""));
    assert!(scrubbed.contains("Banner \"USER's turn\""));
    assert!(scrubbed.contains("src=\"art/lorien.png\""));

    // A Windows path with backslashes, raw and as JSON escapes it.
    let windows = Scrubber::new(
        r"C:\Users\marguerite",
        USER,
        HOST,
        r"C:\Users\marguerite\AppData\Roaming\vellum",
    );
    let raw = r"panicked at C:\Users\Marguerite\vellum\src\main.rs, replay C:\Users\marguerite\AppData\Roaming\vellum\replays\x.json";
    let scrubbed = windows.scrub(raw);
    assert_clean(&scrubbed);
    assert_eq!(
        scrubbed,
        r"panicked at ~\vellum\src\main.rs, replay replays\x.json"
    );
    let escaped = serde_json::to_string(raw).unwrap();
    let scrubbed = windows.scrub(&escaped);
    assert_clean(&scrubbed);
    assert!(scrubbed.contains(r"replay replays\\x.json"));
}

#[test]
fn a_path_under_the_data_folder_becomes_relative_to_it() {
    let scrubber = scrubber();
    assert_eq!(
        scrubber.scrub(&format!("{DATA}/replays/x.json")),
        "replays/x.json"
    );
    assert_eq!(scrubber.scrub(DATA), "<data>");
    // A sibling folder whose name only starts with the data folder's is not under it.
    assert_eq!(
        scrubber.scrub(&format!("{DATA}-old/x.json")),
        "~/Library/Application Support/vellum-old/x.json"
    );
}

#[test]
fn a_name_inside_a_card_name_is_kept() {
    let scrubber = Scrubber::new("/home/crow", "crow", "", "").keeping(["Storm Crow"]);
    assert_eq!(
        scrubber.scrub("crow cast Storm Crow from /home/crow/deck"),
        "USER cast Storm Crow from ~/deck"
    );
}

#[test]
fn a_one_letter_user_name_does_not_mangle_text() {
    let scrubber = Scrubber::new("/home/a", "a", "b", "/home/a/.vellum");
    assert_eq!(
        scrubber.scrub("a bear attacks at /home/a/x and saves /home/a/.vellum/replays/b.json"),
        "a bear attacks at ~/x and saves replays/b.json"
    );
}

#[test]
fn a_root_home_folder_is_not_replaced() {
    let scrubber = Scrubber::new("/", "", "", "");
    assert_eq!(scrubber.scrub("/usr/lib/x"), "/usr/lib/x");
}
