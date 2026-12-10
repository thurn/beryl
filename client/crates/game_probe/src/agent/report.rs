//! The reproduction command for a fault in a game recording.

use std::fmt::Write;

use kit_base::data::profiles::SizeClass;
use kit_probe::agent::{Context, Fault};
use vellum_protocol::protocol::Side;

#[must_use]
pub fn print_fault(fault: &Fault, recording: &str, seat: Side, context: &Context) -> String {
    let seat = match seat {
        Side::YOU => "you",
        Side::OPPONENT => "opponent",
        _ => unreachable!("two seats"),
    };
    let size = format!("{}x{}", context.size.width, context.size.height);
    let mut command = format!("just client tree {recording} --seat {seat}");
    if context.size_class == SizeClass::Compact {
        let _ = write!(command, " --layout {}", context.size_class.legacy_layout());
    }
    let _ = write!(command, " --size {size}");
    fault.print_repro(&format!("client:{recording}/{seat}/{size}"), &command)
}
