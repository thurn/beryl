//! The notices `announce` steps show, as floats of the flat layer (docs/vellum-3d.md, "Verbs"
//! and "Floats"): the turn banner and the other banners across the middle of the window
//! (`floats::BANNER`), the pill above a player's life total that says what their scry did
//! (`floats::SCRY_PILL`), and a coin's flip (`floats::COIN`). The words are the web
//! interface's (`ui/src/stage/notices.ts` and `ui/src/game/TurnBanner.tsx`).
//!
//! - `Prepare` lays out the element of every notice of the playing and waiting
//!   scripts as each update arrives, under the notice's key (`notice::key`), so that a frame
//!   lays nothing out.
//! - `Draw` shows in each float the notice under way there that began last, as
//!   the web's `announced` picks one, and sets its look: it fades in and out over the shares
//!   of its run its kind gives (`notice::Fade`).
//! - The turn banner stands down while a line of the screen's text lies under its band
//!   (`NoticeFloats::turn_hidden`), as the step banner does.

use glam::Vec2;
use std::convert::Infallible;
use vellum_protocol::protocol::{PlayerView, Side};
use vellum_protocol::script::Notice;

use crate::art::orb;
use game_play::notice::{Announced, NoticeRun, Place};
use game_table::table::{HudAnchor, Table};
use game_table::words::Words;
use kit_base::data::profiles::SizeClass;
use kit_base::geometry::Rect;
use kit_base::tokens::{ratio, size, space};
use kit_scene::{Context, Feature, StateUpdate};
use kit_ui::element::{Element, FloatId, floats};
use kit_ui::layout::{FloatLook, Layer};

/// Every float a notice is shown in, with the place that shows there.
const FLOATS: [(FloatId, Place); 8] = [
    (floats::BANNER, Place::Banner),
    (floats::SCRY_PILL[0], Place::Pill(Side::YOU)),
    (floats::SCRY_PILL[1], Place::Pill(Side::OPPONENT)),
    (floats::COIN, Place::Coin),
    (floats::SCRY_PILL[2], Place::Pill(Side::new(2))),
    (floats::SCRY_PILL[3], Place::Pill(Side::new(3))),
    (floats::SCRY_PILL[4], Place::Pill(Side::new(4))),
    (floats::SCRY_PILL[5], Place::Pill(Side::new(5))),
];

/// The floats that show notices, and the key each shows now.
#[derive(Debug, Default)]
pub struct NoticeFloats {
    shown: [Option<u64>; FLOATS.len()],
    turn: Option<TurnMetrics>,
    window_width: Option<f32>,
}

/// Information from the notice's view needed to name the source and the seats.
pub struct Inputs<'a> {
    pub notice: &'a Notice,
    pub view: &'a PlayerView,
    pub turn_width: f32,
    /// Width of the window in logical points, used to keep notice banners inside it.
    pub window_width: f32,
    /// Turns the messages a notice shows into text.
    pub words: &'a Words,
}

impl Feature for NoticeFloats {
    const SOURCE: &'static str = file!();

    type State = Self;
    type Message = Infallible;
    type Inputs<'a> = Inputs<'a>;
    type ViewKey = (
        Notice,
        Option<String>,
        Option<(usize, Option<String>)>,
        u32,
        u32,
    );
    type Command = Infallible;
    type Request = Infallible;

    fn update(
        _: &mut Self,
        message: &Infallible,
        _: &mut Context<'_, Infallible, Infallible>,
    ) -> bool {
        match *message {}
    }

    fn view_key(_: &Self, input: &Inputs<'_>) -> Self::ViewKey {
        (
            input.notice.clone(),
            input.coin_source().map(str::to_owned),
            input
                .roll_seats()
                .map(|(seat, peer)| (seat, peer.map(str::to_owned))),
            input.turn_width.to_bits(),
            input.window_width.to_bits(),
        )
    }

    fn view(_: &Self, input: Inputs<'_>) -> Element {
        // A notice only tells what happened. A press reaches the card beneath it.
        view::element(&input)
            .name(name_of(Place::of(input.notice)))
            .passes(true)
    }
}

impl Inputs<'_> {
    fn coin_source(&self) -> Option<&str> {
        let Notice::Coin { source, .. } = self.notice else {
            return None;
        };
        self.view
            .objects
            .iter()
            .find(|object| object.slot == *source)?
            .name
            .as_deref()
    }

    fn roll_seats(&self) -> Option<(usize, Option<&str>)> {
        let Notice::Roll { outcomes, .. } = self.notice else {
            return None;
        };
        let table = self
            .view
            .table
            .as_ref()
            .filter(|table| table.choosing_first && outcomes.len() == 2)?;
        Some((
            usize::from(table.seat.unwrap_or(0)),
            table.peer_name.as_deref(),
        ))
    }
}

impl super::FloatFeature for NoticeFloats {
    fn floats() -> impl Iterator<Item = FloatId> {
        FLOATS.into_iter().map(|(id, _)| id)
    }
}

/// Lays out the notices of playing and upcoming scripts.
pub struct Prepare<'a, Coming> {
    pub layer: &'a mut Layer,
    pub coming: Coming,
    pub held: &'a [Announced],
    /// Width of the window in logical points.
    pub window_width: f32,
    pub size_class: SizeClass,
    pub words: &'a Words,
}

impl<'a, Coming> StateUpdate<NoticeFloats> for Prepare<'_, Coming>
where
    Coming: Iterator<Item = (usize, &'a [NoticeRun], &'a PlayerView)>,
{
    type Output = ();

    fn apply(self, state: &mut NoticeFloats) -> (bool, ()) {
        let turn = TurnMetrics::for_window(self.window_width, self.size_class);
        state.prepare(
            self.layer,
            self.coming,
            self.held,
            (turn, self.window_width, self.words),
        );
        (false, ())
    }
}

/// Samples the prepared notices under way in a playback frame.
pub struct Draw<'a> {
    pub layer: &'a mut Layer,
    pub notices: &'a [Announced],
    pub now: u64,
    pub table: &'a Table,
    pub visible: bool,
}

impl StateUpdate<NoticeFloats> for Draw<'_> {
    type Output = ();

    fn apply(self, state: &mut NoticeFloats) -> (bool, ()) {
        state.write(self.layer, self.notices, self.now, self.table, self.visible);
        (false, ())
    }
}

impl NoticeFloats {
    /// Lays out in `layer` the element of each notice in `coming` (`Show::coming_notices`),
    /// and forgets those laid out before that are neither coming nor in `held`
    /// (`Show::notices`). The client calls it as each update arrives, so that `write` lays
    /// nothing out and allocates nothing.
    fn prepare<'a>(
        &mut self,
        layer: &mut Layer,
        coming: impl Iterator<Item = (usize, &'a [NoticeRun], &'a PlayerView)>,
        held: &[Announced],
        (turn, window_width, words): (TurnMetrics, f32, &Words),
    ) {
        if self.turn != Some(turn) {
            if self.shown[0].is_some_and(is_turn_key) {
                layer.show_prepared(floats::BANNER, None);
                self.shown[0] = None;
            }
            layer.forget_prepared(floats::BANNER, |key| !is_turn_key(key));
            self.turn = Some(turn);
        }
        let resized = self.window_width != Some(window_width);
        self.window_width = Some(window_width);
        for active in held.iter().filter_map(|notice| notice.turn) {
            Self::prepare_turn(layer, active, turn.width, words);
        }
        let mut keys: Vec<u64> = held.iter().map(|announced| announced.key).collect();
        for (script, runs, view) in coming {
            for run in runs {
                if let Notice::Turn { active } = run.notice {
                    Self::prepare_turn(layer, active, turn.width, words);
                    continue;
                }
                let key = game_play::notice::key(script, run.step);
                keys.push(key);
                let place = Place::of(&run.notice);
                let id = float_of(place);
                if resized {
                    if let Some(at) = FLOATS.iter().position(|(float, _)| *float == id)
                        && self.shown[at] == Some(key)
                    {
                        layer.show_prepared(id, None);
                        self.shown[at] = None;
                    }
                    layer.forget_prepared(id, |prepared| prepared != key);
                }
                layer.prepare(id, key, || {
                    Self::view(
                        self,
                        Inputs {
                            notice: &run.notice,
                            view,
                            turn_width: turn.width,
                            window_width,
                            words,
                        },
                    )
                });
            }
        }
        for (id, _) in FLOATS {
            layer.forget_prepared(id, |key| is_turn_key(key) || keys.contains(&key));
        }
    }

    fn prepare_turn(layer: &mut Layer, side: Side, width: f32, words: &Words) {
        layer.prepare(floats::BANNER, turn_key(side), || {
            view::turn_banner(side, width, words)
                .name("banner")
                .passes(true)
        });
    }

    /// Shows in `layer` the notices of `notices` under way at `now`, placed for `table`, or none of them unless `visible`. Lays nothing out and allocates
    /// nothing for what `prepare` laid out.
    fn write(
        &mut self,
        layer: &mut Layer,
        notices: &[Announced],
        now: u64,
        table: &Table,
        visible: bool,
    ) {
        let layout = table.layout();
        // The banner is placed last, after the pills and the coin it must clear (`turn_hidden`).
        for (at, (id, place)) in FLOATS.into_iter().enumerate().rev() {
            let units = self.turn.map_or(1.0, |turn| turn.scale);
            let showing = (notices.iter())
                .rev()
                .find(|announced| visible && announced.place == place && announced.under_way(now))
                .filter(|announced| {
                    !(announced.turn.is_some()
                        && self.turn_hidden(layer, table, slide(announced, now) * units))
                });
            let want = showing.map(|announced| announced.turn.map_or(announced.key, turn_key));
            if want != self.shown[at] {
                let shown = layer.show_prepared(id, want);
                debug_assert!(shown, "nothing is prepared under {want:?} for float {id:?}");
                if !shown {
                    layer.show_prepared(id, None);
                }
                self.shown[at] = want.filter(|_| shown);
            }
            let Some(announced) = showing else {
                continue;
            };
            let units = if announced.turn.is_some() {
                self.turn.map_or(1.0, |turn| turn.scale)
            } else {
                1.0
            };
            let slide = Vec2::Y * slide(announced, now) * units;
            let mut scale = scale(announced, now) * units;
            let anchor = match (place, layout.bands) {
                // In a banded layout banners cross the middle, the coin sits above it,
                // and a scry's pill sits at the end of its player's lands.
                (Place::Coin, Some(_)) => {
                    HudAnchor::Middle.at(Vec2::new(0.5, 0.0), Vec2::new(0.5, 1.0), slide)
                }
                (Place::Pill(player), Some(bands)) => {
                    let end = Vec2::new(1.0, 0.5);
                    let back = match player {
                        Side::YOU => bands.your_back,
                        _ => bands.opponent_back,
                    };
                    let life = table.life_centre(player);
                    let half =
                        Vec2::new(orb::ART[2], orb::ART[3]) * layout.play.life.orb_scale / 2.0;
                    let pill = layer.float_size(id).unwrap_or_default();
                    let width = bands.right - bands.left;
                    if pill.x * scale > width {
                        scale = width / pill.x;
                    }
                    let drawn = pill * scale;
                    // Keep the pill at the end of the lands. If that edge lacks room beside
                    // the orb, move the pill just past the nearest edge of its artwork.
                    let delta = back.middle() - life.y;
                    let clear = half.y + space::S + drawn.y / 2.0;
                    let overlap =
                        bands.right - drawn.x < life.x + half.x + space::S && delta.abs() < clear;
                    let mut y = if overlap {
                        clear.copysign(delta) - delta
                    } else {
                        0.0
                    };
                    // The viewer's dock sits at the right end of `your_strip`, overlapping the
                    // lower half of `your_back`, so move the viewer's pill above it (and above
                    // the orb if it reaches left into the orb's art).
                    if player == Side::YOU {
                        let dock_clear = -(drawn.y / 2.0 + space::S);
                        if y > dock_clear {
                            let pill_top = back.middle() + dock_clear - drawn.y / 2.0;
                            let hits_orb = bands.right - drawn.x < life.x + half.x + space::S
                                && pill_top < life.y + half.y + space::S;
                            y = if hits_orb { -clear - delta } else { dock_clear };
                        }
                    }
                    // Floats scale around their centres. Restore the right edge after fitting.
                    let x = (pill.x - drawn.x) / 2.0;
                    HudAnchor::BackStrip(player).at(end, end, Vec2::new(x, y))
                }
                (Place::Banner | Place::Coin, _) => {
                    HudAnchor::Middle.at(Vec2::splat(0.5), Vec2::splat(0.5), slide)
                }
                // The orb is drawn over floats, so a pill must clear the orb's art, not just
                // the number: it sits on the side of the orb that faces the middle of the
                // table, above your orb and below the opponent's.
                (Place::Pill(player), None) => {
                    let clear = orb::ART[3] * layout.play.life.orb_scale / 2.0 + space::S;
                    match player {
                        Side::YOU => HudAnchor::Life(player).at(
                            Vec2::ZERO,
                            Vec2::new(0.5, 1.0),
                            slide - Vec2::Y * clear,
                        ),
                        _ => HudAnchor::Life(player).at(
                            Vec2::ZERO,
                            Vec2::new(0.5, 0.0),
                            slide + Vec2::Y * clear,
                        ),
                    }
                }
            };
            layer.anchor_float(
                id,
                anchor,
                FloatLook {
                    opacity: opacity(announced, now),
                    scale,
                    icon_progress: progress(announced, now),
                    ..FloatLook::default()
                },
            );
        }
    }
}

impl NoticeFloats {
    /// Whether the turn banner stands down because a line of the screen's text, an open
    /// inspector or refusal float, or another notice's pill or coin lies under its band, as the phone's prompt pill does when a
    /// prompt opens in the upkeep, such as "Pay {U}." for Stasis, or an inspected card crosses the
    /// middle of the table. The banner only marks the moment, as the step banner does, so what the
    /// prompt or inspector shows matters more.
    fn turn_hidden(&self, layer: &Layer, table: &Table, y_slide: f32) -> bool {
        let Some(turn) = self.turn else {
            return false;
        };
        let middle = table.middle();
        let (width, height) = (
            turn.width * turn.scale,
            size::TURN_BANNER_BAND_HEIGHT * turn.scale,
        );
        let band = Rect {
            x: middle.x + (middle.width - width) / 2.0,
            y: middle.y + (middle.height - height) / 2.0 + y_slide,
            width,
            height,
        };
        layer.screen_text_meets(band)
            || layer.float_text_meets(floats::INSPECTOR, band)
            || layer.float_text_meets(floats::REFUSAL, band)
            || FLOATS
                .iter()
                .filter(|(id, _)| *id != floats::BANNER)
                .any(|(id, _)| layer.float_text_meets(*id, band))
    }
}

/// The turn banner fills the stage on desktop and uses the compact banner's fixed width and scale
/// on a phone.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TurnMetrics {
    width: f32,
    scale: f32,
}

impl TurnMetrics {
    fn for_window(width: f32, size_class: SizeClass) -> Self {
        match size_class {
            SizeClass::Regular => Self { width, scale: 1.0 },
            SizeClass::Compact => Self {
                width: size::TURN_BANNER_COMPACT_WIDTH,
                scale: ratio::TURN_BANNER_COMPACT_SCALE,
            },
        }
    }
}

// Each side reuses one prepared turn banner until the window changes. Script keys occupy the
// low end of the range (`notice::key`).
const fn turn_key(side: Side) -> u64 {
    match side {
        Side::YOU => u64::MAX,
        _ => u64::MAX - 1,
    }
}

const fn is_turn_key(key: u64) -> bool {
    key >= u64::MAX - 1
}

/// The float `place` is shown in.
fn float_of(place: Place) -> FloatId {
    FLOATS
        .iter()
        .find(|(_, shows)| *shows == place)
        .map_or(floats::BANNER, |(id, _)| *id)
}

/// What the tree calls the float `place` is shown in: each its own name, since two notices may
/// stand at once.
const fn name_of(place: Place) -> &'static str {
    match place {
        Place::Banner => "banner",
        Place::Pill(side) => match side.index() {
            0 => "your pill",
            1 => "opponent's pill",
            2 => "opponent 2's pill",
            3 => "opponent 3's pill",
            4 => "opponent 4's pill",
            _ => "opponent 5's pill",
        },
        Place::Coin => "coin",
    }
}

/// How opaque `announced` is at `now`: rising from 0 to 1 over the first `fade_in` of its run,
/// and falling back to 0 over the last `fade_out` (`notice::Fade`).
fn opacity(announced: &Announced, now: u64) -> f32 {
    let over = announced.over;
    if over.duration() == 0 {
        return 1.0;
    }
    #[expect(clippy::cast_precision_loss, reason = "a notice lasts seconds at most")]
    let through = (now.saturating_sub(over.from)) as f32 / over.duration() as f32;
    (through / announced.fade.fade_in)
        .min((1.0 - through) / announced.fade.fade_out)
        .clamp(0.0, 1.0)
}

/// How much larger than laid out `announced` is drawn at `now`: `Fade::scale_from` as it starts
/// to fade in, growing linearly to 1 as it finishes fading in.
fn scale(announced: &Announced, now: u64) -> f32 {
    let from = announced.fade.scale_from;
    let grown = (progress(announced, now) / announced.fade.fade_in).min(1.0);
    from + (1.0 - from) * grown
}

/// How far down, in points, `announced` has moved at `now`: none until `ratio::TURN_BANNER_SLIDE_AT` of its run, then
/// linearly to `Fade::slide`.
fn slide(announced: &Announced, now: u64) -> f32 {
    let start = ratio::TURN_BANNER_SLIDE_AT;
    announced.fade.slide * ((progress(announced, now) - start) / (1.0 - start)).clamp(0.0, 1.0)
}

/// How far through its run `announced` is at `now`, from 0 to 1.
#[expect(clippy::cast_precision_loss, reason = "a notice lasts seconds at most")]
fn progress(announced: &Announced, now: u64) -> f32 {
    let over = announced.over;
    if over.duration() == 0 {
        return 1.0;
    }
    (now.saturating_sub(over.from)) as f32 / over.duration() as f32
}

mod view;
pub use view::step_banner;
