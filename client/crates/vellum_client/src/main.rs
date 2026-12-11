//! `vellum`, the app (docs/vellum-3d.md, "Driving the running app"). `just client app` runs it.
//! At the end of a run it prints the frame log's summary and the log's path.

use std::process::ExitCode;

use vellum_client::app;
use vellum_client::options::{Options, TOOLS, usage};

fn main() -> ExitCode {
    // First, so that the monitor never creates a window, an application or a Dock icon.
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    if let Some(status) = crash_monitor() {
        return status;
    }
    app::telemetry::process_started();
    app::record_commit();
    // Before the crash reporter, whose hook telemetry installs when it starts and which calls
    // this one after it (`app::telemetry`).
    vellum_session::journal::install_panic_hook();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.iter().any(|argument| argument == "--help") {
        println!("{}", usage(TOOLS));
        return ExitCode::SUCCESS;
    }
    let options = match Options::parse(&arguments, TOOLS) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("vellum: {error}");
            return ExitCode::from(2);
        }
    };
    #[cfg(feature = "tools")]
    if let Some(path) = &options.write_fixture {
        let Some(name) = &options.fixture else {
            eprintln!("vellum: --write-fixture needs --fixture");
            return ExitCode::from(2);
        };
        return match vellum_client::fixture::write(name, std::path::Path::new(path)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => failed(&error),
        };
    }
    #[cfg(feature = "tools")]
    if options.completion_list {
        return match vellum_client::autoplay::list::print() {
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
        return match vellum_client::freeze_install::freeze(folder) {
            Ok(frozen) => {
                println!("{}", frozen.print());
                ExitCode::SUCCESS
            }
            Err(error) => failed(&error),
        };
    }
    if app::journal::claim_data_folder(&options, || {
        vellum_shell::Dirs::for_installed_app(vellum_shell::Profile::current())
    })
    .is_err()
    {
        vellum_host::dialog::error("Vellum", "Vellum is already running.");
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

/// Plays the `--autoplay` run the options give and prints its result: 0 when the game ended,
/// or a `--scenario` run's decision was finished, with no fault, 1 when it failed.
#[cfg(feature = "tools")]
fn autoplay(options: &Options, seed: u64) -> ExitCode {
    use vellum_client::autoplay::{self, Run, Start};
    let size = options
        .autoplay_window
        .map_or(autoplay::REGULAR_WINDOW, |(width, height)| {
            kit_ui::input::Size {
                width: f32::from(width),
                height: f32::from(height),
            }
        });
    let run = Run {
        seed,
        start: match &options.autoplay_scenario {
            Some((card, scenario)) => Start::Scenario {
                card: card.clone(),
                scenario: scenario.clone(),
            },
            None => Start::Deck {
                deck: options.deck.clone(),
            },
        },
        seat: if options.seat == 0 {
            vellum_session::Seat::P0
        } else {
            vellum_session::Seat::P1
        },
        size,
    };
    match autoplay::command(&run, options.autoplay_reorder) {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err(report) => {
            eprintln!("{report}");
            ExitCode::from(1)
        }
    }
}

/// Runs the monitor of native crashes (`vellum_telemetry::minidump`) when the command line is
/// `--crash-monitor <socket>`, which the app gives the copy of itself it starts at launch, and
/// gives the status to exit with. `None` for any other command line.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
fn crash_monitor() -> Option<ExitCode> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next()? != vellum_telemetry::minidump::MONITOR_FLAG {
        return None;
    }
    let Some(socket) = arguments.next() else {
        eprintln!("vellum: --crash-monitor needs a socket path");
        return Some(ExitCode::from(2));
    };
    Some(
        match vellum_telemetry::minidump::serve(std::path::Path::new(&socket)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("vellum: {error}");
                ExitCode::from(1)
            }
        },
    )
}

/// Prints `error` and gives the status to exit with: `vellum_inspect`'s
/// `recordings::MISSING_STATUS` when the recordings pack a `--fixture` reads is missing, so
/// that `just client app` and `just client smoke` build the pack and start the app again, and 1
/// otherwise. A release build also shows the error in a native dialog, because a player who
/// double-clicked the app never sees standard error.
fn failed(error: &str) -> ExitCode {
    eprintln!("vellum: {error}");
    #[cfg(feature = "tools")]
    let status = vellum_inspect::recordings::status(error, 1);
    #[cfg(not(feature = "tools"))]
    let status = {
        vellum_host::dialog::error("Vellum", &vellum_host::dialog::friendly(error));
        1
    };
    ExitCode::from(status)
}
