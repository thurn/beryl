//! Bug reports (docs/beryl-3d.md, "Bug reports"): the app's side of the client's bug report.
//! On `Request::FreezeFrame` the host reads back the next frame it draws, which shows the
//! frozen table with nothing of the report, and the element tree of that frame is kept beside
//! it as `just client tree` prints it. On `Request::SaveBug` the report is written with
//! `beryl_session::bugs::write_attached` into the shared bugs folder, off the frame
//! thread: on the session thread in a live game, so that the replay and the latest view are the
//! game's as of the commands sent before it, and on a thread of its own for a replayed
//! recording. Beside the files the web's report has, it holds `tree.txt` and the frame log.
//! `Request::ExportBugs` zips every open report into the Downloads folder.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use crate::frame_log::Attachment;
use app_client::Client;
use app_client::Input;
use app_client::command::Request;
use beryl_host::{Handle, Inbox, spawn_named};
use beryl_render::Picture;
use beryl_session::GameUpdate;
use beryl_session::Sessions;
use beryl_session::bugs::{
    self, Attached, BugReport, Environment, Images, ManualDeck, ManualTable, PageInfo,
    PlaygroundExample, Region,
};
use beryl_session::journal;
use beryl_table_session::TableReportSnapshot;
use kit_probe::agent::{TreeOptions, tree};
use kit_ui::input::{Rect, Size};
use serde_json::json;

use crate::fixture::Replayed;
use crate::session::Commands;

/// The line the app prints, followed by the folder, when a report is saved.
pub const SAVED: &str = "beryl: bug report saved in";
/// The line the app prints, followed by the file, when the reports are exported.
pub const EXPORTED: &str = "beryl: bug reports exported to";

/// How many of the latest views a report keeps as its `fixture.json`.
const VIEWS: usize = 20;

/// What the app keeps for the bug report between its requests.
pub struct Bugs {
    /// Where reports are written: the web app's bugs folder.
    folder: PathBuf,
    /// Every report from this launch carries the same run ID.
    environment: Environment,
    /// Whether the report has asked for a picture the host has not been asked to read back.
    wanted: bool,
    /// Whether the frame just drawn is the report's picture, whose tree the next `after`
    /// keeps.
    tree_due: bool,
    /// For each read-back asked of the host and not yet delivered, whether the live socket and
    /// whether the report asked for it.
    takers: VecDeque<(bool, bool)>,
    picture: Option<Picture>,
    /// Logical size and scale of the frame requested for the report.
    capture: Option<(Size, f32)>,
    tree: Option<String>,
    /// The latest views, oldest first.
    views: VecDeque<GameUpdate>,
    /// The moment of the recording the table was frozen at, when one was replaying.
    replayed: Option<Replayed>,
    /// The host's inbox, which a report written on a thread of its own answers.
    inbox: Option<Inbox>,
    /// Whether the host uploads saved reports, and so is told the folder.
    uploads: Uploads,
    /// The threads that write a report or export the reports, which dropping `Bugs` joins.
    writers: Writers,
}

/// The threads that write a report or export the reports, apart from `Bugs` so that `Bugs` can
/// still be rebuilt from itself.
#[derive(Default)]
struct Writers(Vec<Handle<()>>);

/// Whether the host uploads the reports it saves (a phone's does), and is told the folder with
/// `Request::BugsSaved` at the start and after each save.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Uploads {
    Off,
    /// The host has been told of every report saved.
    Told,
    /// The request is due.
    Due,
}

impl Bugs {
    /// Writes reports into `folder`.
    #[must_use]
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            environment: Environment::for_client_run(),
            wanted: false,
            tree_due: false,
            takers: VecDeque::new(),
            picture: None,
            capture: None,
            tree: None,
            views: VecDeque::new(),
            replayed: None,
            inbox: None,
            uploads: Uploads::Off,
            writers: Writers::default(),
        }
    }

    /// The same, for a host that uploads the reports it saves: the first request it is given
    /// is `Request::BugsSaved`, and another follows each report saved.
    #[must_use]
    pub fn uploading(self) -> Self {
        Self {
            uploads: Uploads::Due,
            ..self
        }
    }

    /// The `Request::BugsSaved` that is due, once.
    pub fn announcement(&mut self) -> Option<Request> {
        if self.uploads != Uploads::Due {
            return None;
        }
        self.uploads = Uploads::Told;
        Some(Request::BugsSaved {
            folder: self.folder.clone(),
        })
    }

    /// Answers reports written on a thread of their own through `inbox`.
    pub fn attach(&mut self, inbox: Inbox) {
        self.inbox = Some(inbox);
    }

    /// The desktop's bugs folder for the profile `BERYL_PROFILE` names (`beryl_shell::Dirs`),
    /// or `$BERYL_BUGS`.
    #[must_use]
    pub fn for_installed_app() -> Self {
        let dirs = beryl_shell::Dirs::for_installed_app(beryl_shell::Profile::current());
        Self::new(dirs.map_or_else(bugs::dir, |dirs| dirs.bugs))
    }

    /// Keeps a view the client was given, for the report's `fixture.json`, and notes a report
    /// saved for upload.
    pub fn seen(&mut self, input: &Input) {
        if matches!(input, Input::BugSaved(Ok(()))) && self.uploads == Uploads::Told {
            self.uploads = Uploads::Due;
        }
        if let Input::Update(update) = input {
            if self.views.len() == VIEWS {
                self.views.pop_front();
            }
            self.views.push_back((**update).clone());
        }
    }

    /// The client has frozen the table for a report: the next frame drawn is its picture.
    /// `replayed` is the moment of the recording being replayed, if one is, which the report's
    /// `ui.json` records so that it can be reopened with no game.
    pub fn freeze(&mut self, replayed: Option<Replayed>) {
        self.wanted = true;
        self.replayed = replayed;
        self.picture = None;
        self.capture = None;
        self.tree = None;
    }

    /// Whether to read back the frame just drawn, for the live socket if `live` or for the
    /// report.
    pub fn capture_wanted(&mut self, live: bool) -> bool {
        let report = std::mem::take(&mut self.wanted);
        self.tree_due = report;
        if live || report {
            self.takers.push_back((live, report));
        }
        live || report
    }

    /// Takes a picture the host read back, and returns it if the live socket asked for it. A
    /// picture that could not be read back, as when the GPU device was lost, is written to the
    /// journal, and the report is saved without one.
    pub fn captured(&mut self, picture: Result<Picture, String>) -> Option<Picture> {
        let (live, report) = self.takers.pop_front()?;
        let picture = match picture {
            Ok(picture) => picture,
            Err(error) => {
                journal::warn(
                    "bugs",
                    "the frame could not be read back for a picture",
                    json!({ "error": error, "report": report }),
                );
                return None;
            }
        };
        match (live, report) {
            (true, true) => {
                self.picture = Some(Picture {
                    pixels: picture.pixels.clone(),
                    width: picture.width,
                    height: picture.height,
                });
                Some(picture)
            }
            (false, true) => {
                self.picture = Some(picture);
                None
            }
            _ => Some(picture),
        }
    }

    /// After a frame: keeps the element tree of the report's picture.
    pub fn after(&mut self, client: &Client) {
        if std::mem::take(&mut self.tree_due) {
            self.capture = Some((client.surface_size(), client.surface_scale()));
            let printed = tree(client.last_frame(), &TreeOptions::default());
            self.tree = Some(printed.unwrap_or_else(|error| error.to_string()));
        }
    }

    /// Writes the report a `Request::SaveBug` asks for, with what was kept for it and the frame
    /// log at `frame_log`: on the session thread of `live`, in a live game, and otherwise on a
    /// thread of its own. Either answers with `Input::BugSaved`.
    pub fn save(
        &mut self,
        request: &Request,
        frame_log: Option<Attachment>,
        live: Option<&Commands>,
    ) {
        let Request::SaveBug {
            description,
            ai,
            region,
            window,
        } = request
        else {
            return;
        };
        let job = Job {
            saving: Saving {
                description: description.clone(),
                ai: *ai,
                region: *region,
                window: *window,
            },
            folder: self.folder.clone(),
            environment: self.environment.clone(),
            picture: self.picture.take(),
            capture: self.capture.take(),
            tree: self.tree.take(),
            frame_log,
            views: self.views.iter().cloned().collect(),
            replayed: self.replayed.take(),
            playground: None,
        };
        match live {
            Some(commands) => commands.save_bug(job),
            None => self.write_apart(job),
        }
    }

    /// Writes `job` on a thread of its own and sends the result to the host's inbox.
    fn write_apart(&mut self, job: Job) {
        let inbox = self.inbox.clone();
        self.start("bug report writer", move || {
            let saved = job.write(None, None);
            if let Some(inbox) = inbox {
                inbox.send(Input::BugSaved(saved));
            }
        });
    }

    /// Starts a thread called `name` running `work`, which dropping `Bugs` joins.
    fn start(&mut self, name: &str, work: impl FnOnce() + Send + 'static) {
        self.writers.0.retain(|writer| !writer.is_finished());
        self.writers.0.push(spawn_named(name, work));
    }

    /// Zips every open report into `beryl-bug-reports.zip` in the Downloads folder, on a thread
    /// of its own, and prints its path; winit offers no save dialog.
    pub fn export(&mut self) {
        let folder = self.folder.clone();
        let destination = downloads().join("beryl-bug-reports.zip");
        self.start("bug report export", move || {
            let saved = bugs::archive::active(&folder)
                .and_then(|folders| bugs::archive::save(&folders, &destination));
            match saved {
                Ok(()) => println!("{EXPORTED} {}", destination.display()),
                Err(error) => eprintln!("beryl: the bug reports were not exported: {error}"),
            }
        });
    }
}

impl Drop for Writers {
    /// Waits for each report being written or exported, and then for each report being filed,
    /// which a writer may have queued: a closing client leaves no thread of its library running,
    /// and a report the player saved or exported is finished first.
    fn drop(&mut self) {
        for writer in self.0.drain(..) {
            // A panic in a writer has been printed, and the report it wrote is incomplete.
            let _ = writer.join();
        }
        // Phone builds have no filing queue (`filing` is desktop-only), so nothing to wait for.
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        bugs::filing::wait();
    }
}

/// What `Request::SaveBug` carries.
struct Saving {
    pub description: String,
    pub ai: bool,
    /// In logical points.
    pub region: Rect,
    pub window: Size,
}

/// A report to write, off the frame thread.
pub struct Job {
    capture: Option<(Size, f32)>,
    saving: Saving,
    folder: PathBuf,
    environment: Environment,
    picture: Option<Picture>,
    tree: Option<String>,
    frame_log: Option<Attachment>,
    views: Vec<GameUpdate>,
    replayed: Option<Replayed>,
    /// The card's playground example the report was saved during, if any.
    playground: Option<PlaygroundExample>,
}

impl Job {
    /// The same report, saved during the game of the card's playground example `example`.
    #[must_use]
    pub fn in_playground(self, example: PlaygroundExample) -> Self {
        Self {
            playground: Some(example),
            ..self
        }
    }

    pub(crate) fn latest_session(&self) -> Option<beryl_session::SessionId> {
        self.views.last().map(|update| update.session)
    }

    /// Writes the report, with what `sessions` knows of the game if there are any: its replay,
    /// its latest view and the agent's latest searches, or `manual` when saved at a manual table.
    ///
    /// # Errors
    ///
    /// When the report cannot be written, with the reason the client shows under its
    /// description.
    pub fn write(
        self,
        sessions: Option<&Sessions>,
        manual: Option<TableReportSnapshot>,
    ) -> Result<(), String> {
        let saving = &self.saving;
        let (window, scale) = self.capture.unwrap_or((saving.window, 1.0));
        // The region is selected on the current surface. If it was rotated after the
        // readback, map the selection onto the frozen picture.
        let region = if window == saving.window {
            saving.region
        } else {
            let x = window.width / saving.window.width.max(1.0);
            let y = window.height / saving.window.height.max(1.0);
            Rect {
                x: saving.region.x * x,
                y: saving.region.y * y,
                width: saving.region.width * x,
                height: saving.region.height * y,
            }
        };
        let png = |picture: &Picture| picture.png();
        let screenshot = (self.picture.as_ref())
            .map(|picture| {
                let pixels = |value: f32| (value * scale).round().max(0.0) as u32;
                png(&picture.crop(
                    pixels(region.x),
                    pixels(region.y),
                    pixels(region.width).max(1),
                    pixels(region.height).max(1),
                ))
            })
            .transpose()?;
        let images = Images {
            window: self.picture.as_ref().map(png).transpose()?,
            screenshot,
        };
        let mut attached = Vec::new();
        if let Some(tree) = self.tree {
            attached.push(Attached {
                name: "tree.txt".to_owned(),
                bytes: tree.into_bytes(),
                note: "the elements of the frozen frame, as `just client tree` prints them"
                    .to_owned(),
            });
        }
        if let Some(log) = self.frame_log
            && let Ok(bytes) = log.read()
        {
            attached.push(Attached {
                name: "frames.jsonl".to_owned(),
                bytes,
                note: "The client's frame log through the bug report request".to_owned(),
            });
        }
        let mut report = build_bug_report(
            saving,
            (window, scale, region),
            self.replayed.as_ref(),
            &self.views,
            manual,
            &mut attached,
        );
        report.playground = self.playground;
        let none;
        let sessions = if let Some(sessions) = sessions {
            sessions
        } else {
            none = Sessions::new(&beryl_cards::CARDS, None, |_| {});
            &none
        };
        let saved = bugs::write_attached(
            &self.folder,
            &report,
            &images,
            &attached,
            sessions,
            &self.environment,
        )
        .map_err(|error| format!("Not saved: {error:?}"))?;
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        bugs::filing::enqueue(&self.folder, &saved.id, bundled_filing());
        println!("{SAVED} {}", saved.path);
        Ok(())
    }
}

fn build_bug_report(
    saving: &Saving,
    (window, scale, region): (Size, f32, Rect),
    replayed: Option<&Replayed>,
    views: &[GameUpdate],
    manual: Option<TableReportSnapshot>,
    attached: &mut Vec<Attached>,
) -> BugReport {
    let manual = manual.map(|table| {
        if let Some(save) = table.save {
            attached.push(Attached {
                name: "table.jsonl".to_owned(),
                bytes: save,
                note: "the manual table's initial state and action log".to_owned(),
            });
        }
        ManualTable {
            kind: table.kind.to_owned(),
            update: table.update,
            decks: table
                .decks
                .into_iter()
                .map(|deck| ManualDeck {
                    seat: deck.seat,
                    name: deck.name,
                    main_cards: deck.main.iter().map(|(_, n)| u32::from(*n)).sum(),
                    side_cards: deck.side.iter().map(|(_, n)| u32::from(*n)).sum(),
                })
                .collect(),
            reopenable: table.reopenable,
        }
    });
    BugReport {
        description: saving.description.clone(),
        ai: saving.ai,
        snapshot: None,
        region: Some(Region {
            x: f64::from(region.x),
            y: f64::from(region.y),
            width: f64::from(region.width),
            height: f64::from(region.height),
        }),
        page: PageInfo {
            url: "client".to_owned(),
            width: f64::from(window.width),
            height: f64::from(window.height),
            scale: f64::from(scale),
        },
        ui_log: match replayed {
            Some(replayed) => json!({
                "client": "Beryl",
                "recording": replayed.recording,
                "seat": replayed.seat,
                "at": replayed.at_ms,
                "ended": replayed.ended,
            }),
            None => json!({ "client": "Beryl" }),
        },
        updates: views
            .iter()
            .map(|update| serde_json::to_value(update).unwrap_or_default())
            .collect(),
        spec: None,
        spec_viewer: false,
        manual,
        playground: None,
    }
}

/// Finder launches the app without the shell's tool paths. A locally built bundle records them.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn bundled_filing() -> Option<(&'static str, &'static str, &'static str)> {
    Some((
        option_env!("BERYL_BUNDLE_BUGS_REPO")?,
        option_env!("BERYL_BUNDLE_BUGS_UV")?,
        option_env!("BERYL_BUNDLE_BUGS_PATH")?,
    ))
}

/// The Downloads folder in the home folder.
fn downloads() -> PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    home.map_or_else(|| Path::new(".").to_owned(), PathBuf::from)
        .join("Downloads")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn announced(bugs: &mut Bugs) -> Option<PathBuf> {
        match bugs.announcement()? {
            Request::BugsSaved { folder } => Some(folder),
            other => panic!("not an announcement: {other:?}"),
        }
    }

    #[test]
    fn an_uploading_host_is_told_the_folder_at_the_start_and_after_each_save() {
        let folder = PathBuf::from("/data/bugs");
        let mut bugs = Bugs::new(folder.clone()).uploading();
        assert_eq!(announced(&mut bugs), Some(folder.clone()));
        assert_eq!(announced(&mut bugs), None, "once");
        bugs.seen(&Input::BugSaved(Err("Not saved".to_owned())));
        assert_eq!(
            announced(&mut bugs),
            None,
            "a failed save has nothing to upload"
        );
        bugs.seen(&Input::BugSaved(Ok(())));
        assert_eq!(announced(&mut bugs), Some(folder));

        let mut silent = Bugs::new(PathBuf::from("/data/other"));
        silent.seen(&Input::BugSaved(Ok(())));
        assert_eq!(announced(&mut silent), None);
    }
}
