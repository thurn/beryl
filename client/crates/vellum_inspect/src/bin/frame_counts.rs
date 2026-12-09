//! Plays one gated board with every frame sent through `gate::frame_counted`, for the
//! instruction-count gate, `just client gate --counts` (`tools/src/vellum_tools/client/counts.py`).
//!
//! The gate runs this under Callgrind in `vellum3d-bench` with collection off at the start. Around
//! each frame the program asks Callgrind, through Valgrind's client requests, to turn collection
//! on and then off, and after it to dump its counts, which also zeroes them. So dump `n` holds
//! exactly the instructions of frame `n - 1`, and one playback gives every frame's count.
//!
//! Client requests, not Callgrind's `--toggle-collect` and `--dump-after` options: on arm64,
//! Callgrind lost track of `frame_counted`'s returns, so it saw each call nested in the one
//! before (`frame_counted'2` in its output) and dumped only once, after the outermost. Played
//! natively, a client request is a few instructions that change nothing, so the program does
//! the same work and counts nothing.
//!
//! Usage: `client-frame-counts <board>`. It prints how many frames it played, so that the gate can
//! check that it read one dump for each.

use std::process::ExitCode;

use vellum_inspect::gate::{BOARDS, Playback, frame_counted};

// Shared with the engine benchmarks, so both profilers send the same requests.
include!("../../../../../engine/crates/vellum_bench/src/callgrind.rs");

fn main() -> ExitCode {
    let mut arguments = std::env::args().skip(1);
    let (Some(name), None) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: client-frame-counts <board>; the boards are {BOARDS:?}");
        return ExitCode::from(2);
    };
    let Some(mut playback) = Playback::new(&name) else {
        eprintln!("client-frame-counts: no gated board {name:?}; the boards are {BOARDS:?}");
        return ExitCode::from(2);
    };
    let mut frames = 0_usize;
    while playback.moment().is_some() {
        client_request(Request::ToggleCollect);
        frame_counted(&mut playback);
        client_request(Request::ToggleCollect);
        client_request(Request::DumpStats);
        frames += 1;
    }
    println!("{frames}");
    ExitCode::SUCCESS
}
