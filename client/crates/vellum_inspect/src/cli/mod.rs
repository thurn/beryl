//! The text commands of `just client` (docs/vellum-3d.md, "The agent interface"): `list`, `info`,
//! `tree`, `diff`, `check`, `moment` and `test`. The `client` program runs [`main`]; `just client` builds it and
//! passes its arguments through.
//!
//! Every printout begins with the command that prints it again, every name it prints can be
//! pasted into the next command, and a wrong command line exits with status 2 and a message that
//! names what would work.

mod check;
mod corpus;
mod explain;
pub use kit_probe::agent::line;
mod listing;
mod map;
mod moment;
#[doc(hidden)]
pub use moment::internal_tests as moment_tests;
pub mod options;
mod records;
mod relabel;
mod story;
mod test;
mod timeline;
#[doc(hidden)]
pub use timeline::internal_tests as timeline_tests;
mod view;

use std::fmt::Write;

use app_client::driver::{Moment, Page};

pub use options::{Options, Spec, Tier, Usage};
pub use view::position_line;

use crate::scene::Scene;
use crate::{pages, recordings, stories};

/// What a command printed and the status it exits with: 0 when it ran, 1 when a check found a
/// fault, 2 when the command line was wrong, and 3 when the recordings pack is missing
/// ([`recordings::MISSING`]), which `just client` builds before running the command again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
    pub stdout: String,
    pub stderr: String,
    pub code: u8,
}

/// One text command.
struct Command {
    name: &'static str,
    /// What `--help` and the listing say it does.
    summary: &'static str,
    /// What follows the name in `--help`, where the command takes no recording: a prefix, or what
    /// it says.
    argument: &'static str,
    /// Two command lines, each with what it does.
    examples: [(&'static str, &'static str); 2],
    spec: Spec,
    /// Its own options, each with what it does, for `--help`.
    own: &'static [(&'static str, &'static str)],
    run: fn(&Options) -> Result<Printed, Usage>,
}

/// What a command printed, and whether it found a fault.
pub(crate) struct Printed {
    text: String,
    fault: bool,
}

impl Printed {
    fn text(text: String) -> Self {
        Self { text, fault: false }
    }
}

const COMMANDS: &[Command] = &[
    Command {
        name: "data",
        summary: "validate the client tuning files",
        argument: "",
        examples: [
            ("just client data", "validate tuning from this checkout"),
            (
                "VELLUM_CLIENT_DATA=/tmp/tuning just client data",
                "validate an alternate directory",
            ),
        ],
        spec: Spec {
            recording: false,
            values: &[],
            switches: &[],
        },
        own: &[],
        run: validate_data,
    },
    Command {
        name: "map",
        summary: "the client’s source and data, from its registries",
        argument: " [kind]",
        examples: [
            ("just client map", "list the kinds and entry counts"),
            (
                "just client map features --json",
                "list client features as JSON",
            ),
        ],
        spec: Spec {
            recording: false,
            values: &[],
            switches: &["--full"],
        },
        own: &[
            ("--full", "show every entry"),
            ("--json", "print the map and its repeat command as JSON"),
        ],
        run: map::run,
    },
    Command {
        name: "list",
        summary: "every recording whose name starts with the prefix, with its length and views",
        argument: " [prefix]",
        examples: [
            ("just client list", "every recording"),
            (
                "just client list verbs",
                "the recordings whose names start with verbs",
            ),
        ],
        spec: Spec {
            recording: false,
            values: &[],
            switches: &["--full"],
        },
        own: &[("--full", "every recording, with none cut")],
        run: listing::list,
    },
    Command {
        name: "info",
        summary: "a recording's moments: views, script steps and prompts with their buttons",
        argument: " <recording>",
        examples: [
            (
                "just client info verbs-zones",
                "every moment, from the first seat",
            ),
            (
                "just client info verbs-zones --seat opponent --json",
                "the second seat's moments as JSON",
            ),
        ],
        spec: Spec {
            recording: true,
            values: &[],
            switches: &["--full"],
        },
        own: &[("--full", "every moment, with none cut")],
        run: listing::info,
    },
    Command {
        name: "tree",
        summary: "the elements on screen at one moment, as an indented tree",
        argument: " <recording>",
        examples: [
            (
                "just client tree verbs-zones --at 1500ms",
                "the tree 1.5 s into the recording",
            ),
            (
                "just client tree verbs-zones --at view:2 --within hand.yours",
                "your hand once the second view is still",
            ),
        ],
        spec: Spec {
            recording: true,
            values: &["--within", "--role", "--to"],
            switches: &["--full", "--records"],
        },
        own: &[
            (
                "--within <place|locator>",
                "only that place or element, whole",
            ),
            ("--role <role>", "only elements of that role"),
            ("--full", "every element, with no place cut short"),
            ("--records", "every element as JSON records with its style"),
            (
                "--to <moment>",
                "beside --records: one line of records for each 60 Hz frame from --at to here",
            ),
        ],
        run: view::tree,
    },
    Command {
        name: "explain",
        summary: "why an element is where it is and looks as it does",
        argument: " <scene> <locator>",
        examples: [
            (
                "just client explain pay-default --at prompt:2 'button \"Auto Pay\"'",
                "the payment button's placement, style and owner",
            ),
            (
                "just client explain verbs-zones --at 1500ms 'card #8' --json",
                "one card's placement and motion as JSON",
            ),
        ],
        spec: Spec {
            recording: true,
            values: &[],
            switches: &[],
        },
        own: &[],
        run: explain::run,
    },
    Command {
        name: "diff",
        summary: "the elements that appeared, left, moved or changed state between two moments",
        argument: " <recording>",
        examples: [
            (
                "just client diff verbs-zones --from 800ms --to 1500ms",
                "what changed between two times",
            ),
            (
                "just client diff verbs-zones --from view:1 --to view:1 --do 'hover card #8'",
                "what hovering a card changes",
            ),
        ],
        spec: Spec {
            recording: true,
            values: &["--from", "--to"],
            switches: &["--full"],
        },
        own: &[
            (
                "--from <moment>",
                "the first moment; --do runs after it (default start)",
            ),
            ("--to <moment>", "the second moment (default end)"),
            ("--full", "every change, with none cut"),
        ],
        run: view::diff,
    },
    Command {
        name: "check",
        summary: "every interface check on every tick of a recording, and the faults",
        argument: " <recording>",
        examples: [
            (
                "just client check verbs-zones",
                "every tick, from the first seat at 1600x900",
            ),
            (
                "just client check verbs-zones --seat opponent --size 1440x900",
                "the second seat in a smaller window",
            ),
        ],
        spec: Spec {
            recording: true,
            values: &[],
            switches: &[],
        },
        own: &[],
        run: check::check,
    },
    Command {
        name: "corpus",
        summary: "one name and count for each distinct recording signature",
        argument: " [prefix...]",
        examples: [
            ("just client corpus", "list the representatives and counts"),
            (
                "just client corpus --update island/",
                "update one card's entries in data/client/corpus.txt",
            ),
        ],
        spec: Spec {
            recording: false,
            values: &[corpus::SNAPSHOT, corpus::AGAINST],
            switches: &[test::UPDATE],
        },
        own: &[
            (
                "--update",
                "write data/client/corpus.txt (scoped to given prefixes, or whole file)",
            ),
            (
                "--sweep [--crate <crate>]",
                "check all card spec moments, one crate at a time",
            ),
        ],
        run: corpus::corpus,
    },
    Command {
        name: "test",
        summary: "interface tests for the corpus and stories, or a recording prefix",
        argument: " [prefix]",
        examples: [
            (
                "just client test",
                "the corpus and stories, at their check times",
            ),
            (
                "just client test client:verbs-zones --every-tick",
                "one recording's tests, checked on every tick",
            ),
        ],
        spec: Spec {
            recording: false,
            values: &[test::STOP_AFTER, options::PROFILE, test::TESTS_FILE],
            switches: &[
                test::EVERY_TICK,
                test::UPDATE,
                test::RAISE,
                test::COMPACT_ONLY,
                test::LIST,
                test::ALL,
                test::FRAME_LIMITS,
            ],
        },
        own: &[
            ("--all", "play every recording in the pack"),
            (
                "--profile <name>",
                "play the fixtures in an explicit test profile",
            ),
            (
                "--tests-file <path>",
                "play exactly the tests named in a file, one a line, or on standard input for `-`",
            ),
            (
                "--every-tick",
                "check every tick instead of the check times, as the sweep does",
            ),
            (
                "--frame-limits",
                "count the frames scheduled across the default corpus and check its limits",
            ),
            (
                "--update",
                "lower data/client/test-faults/ to the faults found, and remove entries at zero",
            ),
            (
                "--raise",
                "beside --update: also raise and add entries; the commit says which bead owns the fault",
            ),
            (
                "--stop-after",
                "start no test after this many seconds, and name the rest as deferred, as the fast check does",
            ),
            (
                "--phone-only",
                "only the phone windows (393x759, 375x647, 430x932), not the desktop ones",
            ),
            (
                "--list",
                "print the names of the tests it would play, one a line, and play none",
            ),
        ],
        run: test::test,
    },
    Command {
        name: "timeline",
        summary: "when each step of each script of a recording begins and ends, as JSON lines",
        argument: " <recording>",
        examples: [
            (
                "just client timeline verbs-zones --seat opponent",
                "one line for each step, as the second seat sees it",
            ),
            (
                "just client timeline --all",
                "every recording and seat, written to a file",
            ),
        ],
        spec: Spec {
            recording: true,
            values: &[],
            switches: &[timeline::ALL],
        },
        own: &[(
            "--all",
            "every recording and seat, in a file under $VELLUM_CACHE/b3d/out; takes no name",
        )],
        run: timeline::timeline,
    },
    Command {
        name: "story",
        summary: "list stories or write a story from a recording's moment",
        argument: " from <recording>",
        examples: [
            (
                "just client story from verbs-zones --at end",
                "write a table story",
            ),
            (
                "just client story from screen/settings --at end --feature settings",
                "write a settings story",
            ),
        ],
        spec: Spec {
            recording: true,
            values: &["--feature", "--out"],
            switches: &[],
        },
        own: &[
            ("--feature <id>", "write one registered feature's view"),
            (
                "--out <path.story>",
                "write to this file instead of a temporary file",
            ),
        ],
        run: story::from,
    },
    Command {
        name: "moment",
        summary: "the moment of a recording whose element tree is nearest a saved tree",
        argument: " <recording>",
        examples: [
            (
                "just client moment <report>/fixture.json --like <report>/tree.txt --size 1728x1117",
                "when a bug report's frozen frame was drawn",
            ),
            (
                "just client moment verbs-zones --like /tmp/tree.txt --from view:3",
                "search from the third view to the end",
            ),
        ],
        spec: Spec {
            recording: true,
            values: &["--like", "--from", "--to"],
            switches: &[],
        },
        own: &[
            ("--like <tree.txt>", "the saved tree, as `tree` prints it"),
            (
                "--from <moment>",
                "the first frame compared (default start)",
            ),
            ("--to <moment>", "the last frame compared (default end)"),
        ],
        run: moment::moment,
    },
    Command {
        name: "export",
        summary: "every recording's messages, as the fixture files the web interface reads",
        argument: " <directory>",
        examples: [
            (
                "just client export /tmp/recordings",
                "writes <name>.<seat>.json for each recording",
            ),
            (
                "just client export /tmp/one --only opening-play",
                "both seats of one recording",
            ),
        ],
        spec: Spec {
            recording: false,
            values: &["--only"],
            switches: &[],
        },
        own: &[("--only <recording>", "only that recording, from both seats")],
        run: timeline::export,
    },
    Command {
        name: "relabel",
        summary: "rewrite the English that stories and fixture files recorded as message ids",
        argument: " <file>...",
        examples: [
            (
                "just client relabel client/crates/app_client/stories/*.story",
                "rewrite these stories in place",
            ),
            (
                "just client relabel --dry-run client/crates/vellum_host/tests/fixtures/cycling-plate.json",
                "report what would change and write nothing",
            ),
        ],
        spec: Spec {
            recording: false,
            values: &[],
            switches: &[relabel::DRY_RUN],
        },
        own: &[(relabel::DRY_RUN, "write nothing, only report")],
        run: relabel::run,
    },
];

fn validate_data(options: &Options) -> Result<Printed, Usage> {
    if let Some(argument) = options.rest.first() {
        return Err(Usage(format!("data takes no argument, got {argument:?}")));
    }
    crate::pages::validate_inspection_profiles().map_err(Usage)?;
    Ok(Printed::text(format!(
        "just client data\nValidated tuning in {}\n",
        crate::data::directory().display()
    )))
}

/// Runs the command line `args`, the arguments after the program's name.
#[must_use]
pub fn main(args: &[String]) -> Ran {
    let Some(first) = args.first() else {
        return Ran {
            stdout: listing_text(),
            ..Ran::default()
        };
    };
    if first == "--help" || first == "-h" {
        return Ran {
            stdout: listing_text(),
            ..Ran::default()
        };
    }
    let Some(command) = COMMANDS.iter().find(|c| c.name == first) else {
        let names: Vec<&str> = COMMANDS.iter().map(|c| c.name).collect();
        let near = options::nearest(first, &names);
        return usage(&Usage(format!(
            "there is no command '{first}'; the nearest are {}. `just client` lists them.",
            near.join(", ")
        )));
    };
    let rest = &args[1..];
    if rest.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Ran {
            stdout: help(command),
            ..Ran::default()
        };
    }
    let rest = if command.name == "story" {
        match rest {
            [] => return main(&["list".to_owned(), "story/".to_owned()]),
            [verb, args @ ..] if verb == "from" => args,
            _ => {
                return usage(&Usage(
                    "write story from <recording> --at <moment>; just client story lists stories"
                        .to_owned(),
                ));
            }
        }
    } else {
        rest
    };
    let printed = Options::parse(command.name, rest, command.spec).and_then(|options| {
        if command.name != "map" {
            crate::data::checkout().map_err(Usage)?;
        }
        (command.run)(&options)
    });
    match printed {
        Ok(printed) => Ran {
            stdout: printed.text,
            stderr: String::new(),
            code: u8::from(printed.fault),
        },
        Err(error) => usage(&error),
    }
}

fn usage(error: &Usage) -> Ran {
    Ran {
        stdout: String::new(),
        stderr: format!("{error}\n"),
        code: if error.0.contains(recordings::MISSING) {
            3
        } else {
            2
        },
    }
}

/// The listing of the text commands, one line each.
fn listing_text() -> String {
    let mut out = String::from("client: The client's text commands\n");
    for command in COMMANDS {
        let _ = writeln!(out, "  {:<8}  {}", command.name, command.summary);
    }
    out.push_str("`client <command> --help` gives a command's options and examples.\n");
    out
}

fn help(command: &Command) -> String {
    let mut out = format!(
        "just client {}{}: {}\n\n",
        command.name, command.argument, command.summary
    );
    if command.spec.recording {
        out.push_str(
            "A recording is named as `just client list` prints it, or by a test's name,\n\
             client:<recording>/<seat>/<width>x<height>.\n\noptions:\n",
        );
        out.push_str(&options::common_help());
    } else if !command.own.is_empty() {
        out.push_str("options:\n");
    }
    for (flag, what) in command.own {
        let _ = writeln!(out, "  {flag}  {what}");
    }
    if command.spec.recording {
        out.push_str(
            "\nA moment is a duration (850ms, 1.25s) or a name `info` prints (start, end, \
             view:2, prompt:1,\nstep:2.0.1), with an optional offset (view:2+250ms). A locator \
             is the start of a tree line.\n",
        );
    }
    out.push_str("\nexamples:\n");
    let width = command.examples.iter().map(|(l, _)| l.len()).max();
    for (line, what) in command.examples {
        let _ = writeln!(out, "  {line:<w$}  {what}", w = width.unwrap_or(0));
    }
    out
}

/// The recording `options` names, in the window, seat and scale they give, at its start.
pub fn open(options: &Options) -> Result<Scene, Usage> {
    if stories::is_story(options.name()) && !stories::is_recording_story(options.name()) {
        Scene::open_with_settings(
            options.name(),
            options.seat,
            options.size_class_override,
            options.size,
            options.scale,
            options.tier,
            options.locale,
            options.font_scale,
        )
        .map_err(Usage)
    } else {
        open_recording(options).map(|page| Scene::Recording(Box::new(page)))
    }
}

fn open_recording(options: &Options) -> Result<Page, Usage> {
    if stories::is_story(options.name()) && !stories::is_recording_story(options.name()) {
        return Err(Usage(format!(
            "{} reads a recording; use tree, check, png or film with a story",
            options.command
        )));
    }
    if !stories::is_recording_story(options.name())
        && !crate::fixture_file::is_fixture_file(options.name())
    {
        options::known(options.name(), options.seat)?;
    }
    let profile = options
        .value(options::PROFILE)
        .map(pages::inspection_profile)
        .transpose()
        .map_err(Usage)?;
    let page = pages::page_with_profile(
        options.name(),
        options.seat,
        options.size,
        options.scale,
        options.size_class_override,
        profile,
        options.locale,
    )
    .map_err(Usage)?;
    Ok(page
        .with_catch_up(options.pace == options::Pace::CatchUp)
        .with_tier(options.tier)
        .with_font_scale(options.font_scale))
}

/// The time of `moment` in `page`'s recording, in nanoseconds since its start.
///
/// # Errors
///
/// When the recording has no such moment, or the moment lies past the recording's end; the
/// message names the moments it has.
pub fn time_of(page: &mut Scene, options: &Options, moment: &Moment) -> Result<u64, Usage> {
    let info = format!("`just client info {}` lists its moments", options.name());
    let time = page
        .time_of(moment)
        .map_err(|error| Usage(format!("{error}\n{info}")))?;
    let end = page.moments().last().map_or(0, |(_, at)| at.0);
    if time > end {
        return Err(Usage(format!(
            "{moment} is past the end of {}, which ends at {}ms. Write a time up to {}ms, or a \
             moment's name such as end or view:1; {info}.",
            options.name(),
            milliseconds(end),
            milliseconds(end),
        )));
    }
    Ok(time)
}

/// Seeks `page` to `moment` and does each of `options`' actions in order.
///
/// # Errors
///
/// When the moment is wrong (see [`time_of`]), or an action's locator names no single
/// uncovered element.
pub fn seek_and_act(page: &mut Scene, options: &Options, moment: &Moment) -> Result<(), Usage> {
    let time = time_of(page, options, moment)?;
    page.seek(&Moment::At(app_client::driver::Duration(time)))
        .map_err(|error| Usage(error.to_string()))?;
    act(page, options)
}

/// Does each of `options`' actions in order.
pub fn act(page: &mut Scene, options: &Options) -> Result<(), Usage> {
    for action in &options.actions {
        page.try_act(action)
            .map_err(|error| Usage(format!("--do: {error}")))?;
    }
    Ok(())
}

/// Nanoseconds as whole milliseconds, rounded down, so that every time printed can be given
/// back to `--at`: a recording that ends at 9240.6 ms ends at 9240ms, and 9241ms is past it.
pub fn milliseconds(nanoseconds: u64) -> u64 {
    nanoseconds / 1_000_000
}
