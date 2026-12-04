//! `beryl`, the app (docs/beryl-3d.md, "Driving the running app"). `just client app` runs it.
//! At the end of a run it prints the frame log's summary and the log's path.

use std::process::ExitCode;

use beryl_client::app;
use beryl_client::options::{Options, TOOLS, usage};

fn main() -> ExitCode {
    // First, so that the monitor never creates a window, an application or a Dock icon.
    #[cfg(any(target_os = "macos", windows))]
    if let Some(status) = crash_monitor() {
        return status;
    }
    app::telemetry::process_started();
    app::record_commit();
    // Before the crash reporter, whose hook telemetry installs when it starts and which calls
    // this one after it (`app::telemetry`).
    beryl_session::journal::install_panic_hook();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.iter().any(|argument| argument == "--help") {
        println!("{}", usage(TOOLS));
        return ExitCode::SUCCESS;
    }
    let options = match Options::parse(&arguments, TOOLS) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("beryl: {error}");
            return ExitCode::from(2);
        }
    };
    #[cfg(feature = "tools")]
    if let Some(path) = &options.write_fixture {
        let Some(name) = &options.fixture else {
            eprintln!("beryl: --write-fixture needs --fixture");
            return ExitCode::from(2);
        };
        return match beryl_client::fixture::write(name, std::path::Path::new(path)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => failed(&error),
        };
    }
    #[cfg(feature = "tools")]
    if let Some(seed) = options.autoplay {
        return autoplay(&options, seed);
    }
    #[cfg(feature = "tools")]
    if let Some(fault) = options.crash_test {
        return app::telemetry::crash_test(&options, fault);
    }
    #[cfg(feature = "tools")]
    if let Some(folder) = &options.freeze_install {
        return match beryl_client::freeze_install::freeze(folder) {
            Ok(frozen) => {
                println!("{}", frozen.print());
                ExitCode::SUCCESS
            }
            Err(error) => failed(&error),
        };
    }
    if app::journal::claim_data_folder(&options, || {
        beryl_shell::Dirs::for_installed_app(beryl_shell::Profile::current())
    })
    .is_err()
    {
        beryl_host::dialog::error("Beryl", "Beryl is already running.");
        return ExitCode::SUCCESS;
    }
    match app::run(&options) {
        Ok(finished) => {
            println!("{}", finished.summary.print(&finished.run));
            println!("frame log: {}", finished.path.display());
            ExitCode::SUCCESS
        }
        Err(error) => failed(&error),
    }
}

/// Plays the `--autoplay` run `options` describe, with the seed `seed`, and prints how it
/// ended: the turn and the hash of the game's end, or why and when it failed and the command
/// that repeats it.
#[cfg(feature = "tools")]
fn autoplay(options: &Options, seed: u64) -> ExitCode {
    use beryl_client::autoplay::{Checks, NoVerdict, Setup, embedded_data, run};

    let data = match embedded_data() {
        Ok(data) => data,
        Err(error) => return failed(&error),
    };
    let (width, height) = options.size;
    let setup = Setup {
        seed,
        deck: options.deck.clone(),
        seat: options.seat,
        size: kit_ui::input::Size {
            width: f32::from(width),
            height: f32::from(height),
        },
    };
    let checks = if options.check {
        Checks::ALL
    } else {
        Checks::NONE
    };
    match run(&setup, data, checks, &mut NoVerdict) {
        Ok(played) => {
            println!(
                "autoplay of seed {seed} ended on turn {} after {} ticks ({}); hash {:016x}",
                played.turn,
                played.actions.len(),
                played.outcome,
                played.hash
            );
            ExitCode::SUCCESS
        }
        Err(failure) => {
            eprintln!("{failure}");
            ExitCode::from(1)
        }
    }
}

/// Runs the monitor of native crashes (`beryl_telemetry::minidump`) when the command line is
/// `--crash-monitor <socket>`, which the app gives the copy of itself it starts at launch, and
/// gives the status to exit with. `None` for any other command line.
#[cfg(any(target_os = "macos", windows))]
fn crash_monitor() -> Option<ExitCode> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next()? != beryl_telemetry::minidump::MONITOR_FLAG {
        return None;
    }
    let Some(socket) = arguments.next() else {
        eprintln!("beryl: --crash-monitor needs a socket path");
        return Some(ExitCode::from(2));
    };
    Some(
        match beryl_telemetry::minidump::serve(std::path::Path::new(&socket)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("beryl: {error}");
                ExitCode::from(1)
            }
        },
    )
}

/// Prints `error` and gives the status to exit with: `beryl_inspect`'s
/// `recordings::MISSING_STATUS` when the recordings pack a `--fixture` reads is missing, so
/// that `just client app` and `just client smoke` build the pack and start the app again, and 1
/// otherwise. A release build also shows the error in a native dialog, because a player who
/// double-clicked the app never sees standard error.
fn failed(error: &str) -> ExitCode {
    eprintln!("beryl: {error}");
    #[cfg(feature = "tools")]
    let status = beryl_inspect::recordings::status(error, 1);
    #[cfg(not(feature = "tools"))]
    let status = {
        beryl_host::dialog::error("Beryl", &beryl_host::dialog::friendly(error));
        1
    };
    ExitCode::from(status)
}
