//! The update notice in the bottom right corner of the start screen and the manual table's
//! lobby. While the app downloads a newer version of itself, or has one ready that it is about to
//! switch to (`Input::Updating`), the notice is a turning spinner beside "Updating". Once the app
//! has switched (`Input::Updated`), the notice says "Updated to v412", with the new version's
//! release number, for [`UPDATED_NS`]. The rest of the time, a build that knows its own release
//! number (`Input::Version`) shows it there as "v412", so a player can say which version a report
//! is about. It is not a control and takes no input, and no other screen or sheet shows it: a
//! match is never interrupted to say the app is updating.
//!
//! On a desktop the notice stands beside the start screen's sound button. A phone's start screen
//! and lobby fill the window down to its bottom edge, so there the notice takes a band of its own
//! at the bottom, as the failure notice takes one at the top, and the screen is laid out above
//! it. The plain version number is left off a phone's layout, where it would take that band
//! for good.

use app_screens::screens::Screen;
use game_hud::art::spinner;
use glam::Vec2;
use kit_base::tokens::{color, size, space, type_style};
use kit_frame::frame::Wake;
use kit_scene::SizeClass;
use kit_ui::element::{Element, Shown, floats, holder, text};
use kit_ui::layout::FloatLook;
use vellum_messages::Msg;

use super::Client;

/// The name of the notice's element in the frame, which tests and the interface checks find it
/// by.
pub const NOTICE: &str = "update notice";

/// How long "Updated to v412" stays after it first shows: ten seconds, in nanoseconds.
pub const UPDATED_NS: u64 = 10_000_000_000;

/// The name of the spinner beside the notice's words.
pub const SPINNER_NAME: &str = "update spinner";

/// The side of the notice's spinner in points: the height of a line of its 14-point text. The
/// atlas holds the spinner's artwork only at `spinner::SIZE`, so its float is scaled down to this.
const SPINNER: f32 = 16.0;

/// What the notice shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Shows {
    #[default]
    Nothing,
    Updating,
    Updated(u64),
    Version(u64),
}

/// What the client knows about updates, and what its notice shows.
#[derive(Clone, Debug, Default)]
pub struct UpdateNotice {
    /// Whether an update is on its way, as `Input::Updating` last said.
    updating: bool,
    /// The release number the app has just switched to, until its message has had its time.
    updated: Option<u64>,
    /// The release number of the version that is running, when the host knows it.
    pub(super) version: Option<u64>,
    /// Client clock (ns) when "Updated to" first showed.
    updated_since: Option<u64>,
    /// Client clock (ns) when the spinner started to turn.
    spinning_since: u64,
    /// What the notice's float holds now.
    shown: Shows,
}

impl UpdateNotice {
    /// Whether the notice's spinner is turning, which wants a frame painted at the display's
    /// rate.
    #[must_use]
    pub fn turning(&self) -> bool {
        self.shown == Shows::Updating
    }
}

impl Client {
    /// The updater started or stopped having an update on its way.
    pub(super) fn set_updating(&mut self, updating: bool) {
        self.features.update_notice.updating = updating;
        self.wake = Wake::Now;
    }

    /// The app has just switched to the version whose release number is `serial`.
    pub(super) fn set_updated(&mut self, serial: u64) {
        let notice = &mut self.features.update_notice;
        notice.updated = Some(serial);
        notice.updated_since = None;
        self.set_version(serial);
    }

    /// The version that is running has the release number `serial`.
    pub(super) fn set_version(&mut self, serial: u64) {
        self.features.update_notice.version = Some(serial);
        if self.menu_page() == Some(app_screens::screens::start::menu::Page::About) {
            self.show_screen();
        }
        self.wake = Wake::Now;
    }

    /// Shows, hides and places the notice for the frame at `now`, and turns its spinner. The
    /// spinner asks for frames through `Client::display_wake`, as the opponent's thinking spinner
    /// does, so it never keeps a story or a test from coming to rest.
    pub(super) fn place_update_notice(&mut self, now: u64) {
        let on_screen = matches!(self.features.screen, Screen::Start | Screen::Lobby)
            && self.features.sheet.is_none();
        let show_version = !self.compact() && self.menu_page().is_none();
        let notice = &mut self.features.update_notice;
        let updated = notice.updated.and_then(|serial| {
            let since = *notice.updated_since.get_or_insert(now);
            let showing = now.saturating_sub(since) < UPDATED_NS;
            if !showing {
                notice.updated = None;
            }
            showing.then_some(serial)
        });
        let version = notice.version.filter(|_| show_version);
        let wanted = if !on_screen {
            Shows::Nothing
        } else if notice.updating {
            Shows::Updating
        } else if let Some(serial) = updated {
            Shows::Updated(serial)
        } else if let Some(serial) = version {
            Shows::Version(serial)
        } else {
            Shows::Nothing
        };
        if wanted != notice.shown {
            notice.shown = wanted;
            notice.spinning_since = now;
            let element = match wanted {
                Shows::Nothing => None,
                Shows::Updating => Some(view(&self.words.format(&Msg::screen_updating()))),
                Shows::Updated(serial) => Some(view(
                    &self.words.format(&Msg::screen_updated(serial.to_string())),
                )),
                Shows::Version(serial) => Some(view(
                    &self.words.format(&Msg::screen_version(serial.to_string())),
                )),
            };
            self.layer.float(floats::UPDATE, element);
            let ring = (wanted == Shows::Updating).then(ring);
            self.layer.float(floats::UPDATE_SPINNER, ring);
            if self.compact() {
                self.resize(self.window);
            }
        }
        if wanted == Shows::Nothing {
            return;
        }
        let window = self.window;
        let (right, bottom) = (
            window.size.width - window.safe_area.right,
            window.size.height - window.safe_area.bottom,
        );
        let (point, anchor) = if self.compact() {
            (
                Vec2::new(right - size::START_CORNER, bottom - space::S),
                Vec2::ONE,
            )
        } else {
            // Level with the sound button in the start screen's bottom right corner, to its left,
            // a button gap (the menu's usual space between neighbouring controls) away from it.
            let corner = size::START_CORNER + size::ICON_BUTTON;
            (
                Vec2::new(
                    right - corner - space::M,
                    bottom - size::START_CORNER - size::ICON_BUTTON / 2.0,
                ),
                Vec2::new(1.0, 0.5),
            )
        };
        let turn = self.data().hud.thinking.turn_ns();
        let turns =
            (now.saturating_sub(self.features.update_notice.spinning_since) as f32 / turn).fract();
        let look = FloatLook {
            point,
            anchor,
            ..FloatLook::default()
        };
        self.layer.set_float_look(floats::UPDATE, look);
        if wanted == Shows::Updating
            && let Some(words) = self.layer.float_size(floats::UPDATE)
        {
            // Centred on the words' line, to their left. The words' holder pads them, which
            // leaves the gap.
            let left = point.x - anchor.x * words.x;
            let middle = point.y + (0.5 - anchor.y) * words.y;
            let look = FloatLook {
                point: Vec2::new(left, middle),
                anchor: Vec2::new(1.0, 0.5),
                scale: SPINNER / spinner::SIZE,
                icon_progress: turns,
                ..FloatLook::default()
            };
            self.layer.set_float_look(floats::UPDATE_SPINNER, look);
        }
    }

    /// The height of the band the notice takes at the bottom of a phone's screen while it shows,
    /// and otherwise none.
    pub(super) fn update_band(&self) -> f32 {
        (self.layer.float_size(floats::UPDATE))
            .filter(|_| self.compact())
            .map_or(0.0, |notice| notice.y + 2.0 * space::S)
    }

    fn compact(&self) -> bool {
        self.window.size_class == Some(SizeClass::Compact)
    }

    /// When "Updated to" is due to go, while it shows.
    pub(super) fn update_notice_due(&self) -> Option<u64> {
        let notice = &self.features.update_notice;
        matches!(notice.shown, Shows::Updated(_))
            .then_some(notice.updated_since?)
            .map(|since| since.saturating_add(UPDATED_NS))
    }
}

/// The notice's words, in dim 14-point text on no panel.
fn view(words: &str) -> Element {
    holder().name(NOTICE).passes(true).child(
        text(words)
            .style(type_style::START_ABOUT)
            .color(color::TEXT_DIM),
    )
}

/// The spinner at the size of its artwork, which its float scales down.
fn ring() -> Element {
    let mut ring = holder()
        .name(SPINNER_NAME)
        .width(spinner::SIZE)
        .height(spinner::SIZE)
        .passes(true);
    ring.shows = Some(Shown::Layers(spinner::artwork()));
    ring
}
