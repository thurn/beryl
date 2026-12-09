//! The attributes the desktop host builds its window with.

use vellum_host::{MIN_HEIGHT, MIN_WIDTH, WindowMode, attributes};
use winit::dpi::{LogicalSize, Size};

fn logical(size: Size) -> (f64, f64) {
    let size: LogicalSize<f64> = size.to_logical(1.0);
    (size.width, size.height)
}

#[test]
fn a_window_a_person_opens_has_the_minimum_size() {
    let made = attributes("Vellum", (1440.0, 900.0), WindowMode::Foreground);
    assert_eq!(
        logical(made.inner_size.expect("inner size")),
        (1440.0, 900.0)
    );
    assert_eq!(
        logical(made.min_inner_size.expect("minimum")),
        (1024.0, 640.0)
    );
    assert_eq!((MIN_WIDTH, MIN_HEIGHT), (1024.0, 640.0));
}

#[test]
fn a_size_below_the_minimum_is_not_clamped() {
    let made = attributes("Vellum", (375.0, 647.0), WindowMode::Background);
    assert_eq!(
        logical(made.inner_size.expect("inner size")),
        (375.0, 647.0)
    );
    assert!(made.min_inner_size.is_none());
}
