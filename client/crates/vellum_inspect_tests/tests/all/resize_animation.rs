//! Resizes the window during animations across both the desktop and phone test matrices and
//! checks every frame and motion track after each resize.

use app_client::driver::TICK;
use game_probe::agent::steps;
use game_table::table::Window;
use kit_base::data::profiles::SizeClass;
use kit_probe::agent::checks;
use vellum_inspect::pages;
use vellum_protocol::protocol::Side;

/// One recording per verb family: a cast with an arrow, a combat with blockers, a trigger notice,
/// a draw of several, and a stack entry.
const RECORDINGS: [(&str, &str); 5] = [
    ("cast with an arrow", "arrow-spell"),
    ("combat with blockers", "verbs-combat"),
    ("trigger notice", "stack-trigger"),
    (
        "draw of several",
        "fable-of-the-mirror-breaker/chapter-two-discards-two-and-draws-two",
    ),
    ("stack entry", "stack-counter"),
];

const MINIMUM_RESIZES: usize = 8;

fn format_window(window: Window) -> String {
    format!(
        "{}x{}@{}",
        window.size.width, window.size.height, window.scale
    )
}

fn tick_count(recording: &str, size_class: SizeClass, window: Window) -> usize {
    let mut page = pages::page(recording, Side::YOU, size_class, window.size)
        .unwrap_or_else(|why| panic!("{recording}: {why}"))
        .with_scale(window.scale);
    let mut ticks = 0;
    while !page.ended() {
        page.step(TICK);
        ticks += 1;
    }
    ticks
}

fn check_resizes_in_matrix(family: &str, recording: &str, size_class: SizeClass) {
    let data = crate::test_data::data();
    let windows: Vec<Window> = data
        .profiles
        .for_size_class(size_class)
        .test_windows()
        .collect();
    assert!(
        windows.len() >= 2,
        "{size_class:?}: expected at least two test windows"
    );

    let total_ticks = tick_count(recording, size_class, windows[0]);
    let every_n = (total_ticks / MINIMUM_RESIZES).max(1);

    let mut page = pages::page(recording, Side::YOU, size_class, windows[0].size)
        .unwrap_or_else(|why| panic!("{recording}: {why}"))
        .with_scale(windows[0].scale);
    page.record();

    let mut current_window = windows[0];
    let mut previous_window = windows[0];
    let mut window_index = 0usize;
    let mut resizes = 0usize;
    let mut tick = 0usize;

    while !page.ended() {
        page.step(TICK);
        tick += 1;

        if tick.is_multiple_of(every_n) {
            window_index = (window_index + 1) % windows.len();
            previous_window = current_window;
            current_window = windows[window_index];
            page.resize(current_window);
            resizes += 1;
        }

        if resizes > 0 {
            let context = page.context();
            let frame = page.frame();
            let frame_faults = checks::check(frame, &context);
            assert!(
                frame_faults.is_empty(),
                "{family} ({recording}) {size_class:?} at tick {tick} ({} -> {}): frame faults:\n{}",
                format_window(previous_window),
                format_window(current_window),
                frame_faults
                    .iter()
                    .map(|fault| format!("- {:?}: {}", fault.rule, fault.message))
                    .collect::<Vec<_>>()
                    .join("\n")
            );

            let mut motion_faults = Vec::new();
            for script in page
                .history()
                .iter()
                .filter(|script| script.start.is_some())
            {
                motion_faults.extend(steps::rest_equals_placement(script));
                motion_faults.extend(steps::step_times(script));
                motion_faults.extend(steps::crowded(script, page.data().audit));
            }
            assert!(
                motion_faults.is_empty(),
                "{family} ({recording}) {size_class:?} at tick {tick} ({} -> {}): motion faults:\n{}",
                format_window(previous_window),
                format_window(current_window),
                motion_faults
                    .iter()
                    .map(|fault| format!("- {:?}: {}", fault.rule, fault.message))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
        }
    }

    assert!(
        resizes >= MINIMUM_RESIZES,
        "{family} ({recording}) {size_class:?}: expected at least {MINIMUM_RESIZES} resizes, got {resizes} over {total_ticks} ticks"
    );
}

#[test]
fn resizing_at_every_nth_tick_of_animations_has_no_check_fault() {
    for (family, recording) in RECORDINGS {
        for size_class in [SizeClass::Regular, SizeClass::Compact] {
            check_resizes_in_matrix(family, recording, size_class);
        }
    }
}
