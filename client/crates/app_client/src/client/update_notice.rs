//! The menu and the lobby reserve a line inside the card for an update.
//! The original Start layout uses a corner float on desktop and a separate
//! band on phones. A sheet or a match hides the notice. Only About keeps
//! the installed version visible in the menu after the ten-second message.
//!
//! Only the spinner turns on every frame. Changes to the notice itself
//! remeasure the remaining space for the controls.

use app_screens::screens::Screen;
use game_hud::art::spinner;
use glam::Vec2;
use kit_base::tokens::{color, size, space, type_style};
use kit_frame::frame::Wake;
use kit_scene::SizeClass;
use kit_ui::element::{Align, Element, Shown, TextAlign, floats, holder, text};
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
    /// The message currently visible.
    shown: Shows,
    /// Whether the notice occupies the foot of an Amethyst card.
    in_card: bool,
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
        let in_card = self.notice_card();
        let on_screen = (in_card || matches!(self.features.screen, Screen::Start | Screen::Lobby))
            && self.features.sheet.is_none()
            && !(in_card && self.features.failure.is_some());
        let show_version = !self.compact() && !in_card;
        let notice = &mut self.features.update_notice;
        let updated = notice
            .updated
            .filter(|_| !in_card || (on_screen && !notice.updating))
            .and_then(|serial| {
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
        if wanted != notice.shown || (wanted != Shows::Nothing && in_card != notice.in_card) {
            let was_card = notice.in_card;
            notice.in_card = in_card;
            notice.shown = wanted;
            notice.spinning_since = now;
            let element = match wanted {
                _ if in_card => None,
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
            let ring = (wanted == Shows::Updating).then(|| ring(in_card));
            self.layer.float(floats::UPDATE_SPINNER, ring);
            if self.compact() && (!in_card || !was_card) {
                self.resize(self.window);
            } else if in_card || was_card {
                self.show_screen();
            }
        }
        if wanted != Shows::Nothing {
            self.position_update(now, wanted);
        }
    }

    /// Reserve the same space on either side of the text so translating it
    /// cannot push the spinner outside the card.
    pub(super) fn menu_update(&self) -> Option<Element> {
        let label = match self.features.update_notice.shown {
            Shows::Updating => Msg::screen_updating(),
            Shows::Updated(serial) => Msg::screen_updated(serial.to_string()),
            _ => return None,
        };
        let pad = SPINNER + 2.0 * space::M;
        let mut line = holder()
            .name(NOTICE)
            .passes(true)
            .height(size::AMETHYST_TARGET)
            .align_items(Align::Center)
            .child(
                text(&self.words.format(&label))
                    .style(type_style::AMETHYST_HELP)
                    .color(color::AMETHYST_HEADING)
                    .min_width(0.0)
                    .grow(1.0)
                    .text_align(TextAlign::Center)
                    .fit(true),
            );
        line.style.padding = [0.0, pad, 0.0, pad];
        Some(line)
    }

    fn position_update(&mut self, now: u64, wanted: Shows) {
        let turn = self.data().hud.thinking.turn_ns();
        let turns =
            (now.saturating_sub(self.features.update_notice.spinning_since) as f32 / turn).fract();
        if self.features.update_notice.in_card {
            if wanted == Shows::Updating {
                let window = self.layout_window();
                let compact = self.show.table().profile().screen_column().is_some();
                let card = kit_ui::widgets::amethyst::Card::fit(window, compact);
                let safe = window.safe_rect();
                let x = safe.x + f32::midpoint(safe.width - card.width, SPINNER) + space::M;
                let y = safe.y + (safe.height + card.height - size::AMETHYST_TARGET) / 2.0;
                self.layer.set_float_look(
                    floats::UPDATE_SPINNER,
                    FloatLook {
                        point: Vec2::new(x, y),
                        anchor: Vec2::splat(0.5),
                        scale: SPINNER / spinner::SIZE,
                        icon_progress: turns,
                        ..FloatLook::default()
                    },
                );
            }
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
            .filter(|_| self.compact() && !self.features.update_notice.in_card)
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
fn ring(in_card: bool) -> Element {
    let mut ring = holder()
        .name(SPINNER_NAME)
        .width(spinner::SIZE)
        .height(spinner::SIZE)
        .passes(true);
    ring.shows = Some(Shown::Layers(if in_card {
        spinner::menu_artwork()
    } else {
        spinner::artwork()
    }));
    ring
}
