//! The step banner, as the web interface's `StepBanner` shows it (`ui/src/game/StepBanner.tsx`,
//! `combatBanner` in `ui/src/game/stepLabels.ts`): during combat, "Combat" over what is being
//! declared, what has been, or the damage, such as "Combat" over "Blockers declared", in the
//! band between the opponent's life orb and their permanents.
//!
//! - The banner's duration is set by `banner_ms` in `hud.json`. It starts on the first frame
//!   whose view at rest calls for it. It can show again after the view stops calling for it,
//!   as in the web's `useBannerUp`.
//! - The banner is a float (`floats::STEP_BANNER`), laid out ahead (`Prepare`), so that
//!   the frame that shows or hides it lays nothing out and allocates nothing.
//! - The banner stands down while it would cover a line of the screen's text, such as the
//!   phone's prompt pill, which the phone lays out in the same band between the opponent's
//!   permanents and the player's. What the prompt asks matters more than the step it is asked
//!   in, and the phone has no free row to move either into.
//! - The banner also stands down while a notice banner (`floats::BANNER`), such as a spell's
//!   title, has a line of text in its place, so that the two never draw text over each other.
//! - The thinking indicator beneath the opponent's orb lies in the banner's space, so it hides
//!   while the banner is up and at a manual table. The prepared float
//!   supplies the Baseline spinner. Enhanced draws orbiting comets at the same anchor.

use crate::art::spinner;
use glam::Vec2;
use vellum_protocol::protocol::{Combat, Kind, PlayerView, Side, Status, Step};

use crate::hud::counts::index;
use game_table::table::{HudAnchor, Table};
use game_table::words::Words;
use kit_base::atlas::Tier;
use kit_base::geometry::Rect;
use kit_base::geometry::plane::ScreenPlane;
use kit_base::{data::hud::Hud, tokens::size};
use kit_frame::frame::{Band, Draw as FrameDraw, FrameBuilder, Vfx};
use kit_fx::effects::vfx::loop_time_s;
use kit_scene::{Context, Feature, StateUpdate};
use kit_ui::element::{Element, FloatId, floats};
use std::convert::Infallible;
use vellum_messages::Msg;

mod view;
use kit_ui::layout::{FloatLook, Layer};

/// Every detail a banner shows, in the order `combat_banner` tells them.
const DETAILS: [fn() -> Msg; 5] = [
    Msg::hud_banner_declare_attackers,
    Msg::hud_banner_declare_blockers,
    Msg::hud_banner_attackers_declared,
    Msg::hud_banner_blockers_declared,
    Msg::hud_banner_combat_damage,
];

/// The key the thinking ring is laid out under.
const RING: u64 = 0;

/// What the banner and the thinking ring show now.
#[derive(Debug, Default)]
pub struct Banner {
    /// The detail the view at rest calls for, by index in `DETAILS`, and since when.
    wanted: Option<(usize, u64)>,
    /// The detail the banner float shows, if any.
    shown: Option<usize>,
    /// When the thinking indicator began showing, on the frame clock, if it is visible.
    thinking_since: Option<u64>,
}

impl Feature for Banner {
    const SOURCE: &'static str = file!();

    type State = Self;
    type Message = Infallible;
    type Inputs<'a> = Inputs<'a>;
    type ViewKey = usize;
    type Command = Infallible;
    type Request = Infallible;

    fn update(
        _: &mut Self,
        message: &Infallible,
        _: &mut Context<'_, Infallible, Infallible>,
    ) -> bool {
        match *message {}
    }

    fn view_key(_: &Self, input: &Inputs<'_>) -> usize {
        input.detail
    }

    fn view(_: &Self, input: Inputs<'_>) -> Element {
        view::banner(input.detail, input.words)
    }
}

impl super::FloatFeature for Banner {
    fn floats() -> impl Iterator<Item = FloatId> {
        [floats::STEP_BANNER, floats::THINKING].into_iter()
    }
}

/// What the banner shows: the detail at an index in `DETAILS`.
pub struct Inputs<'a> {
    pub detail: usize,
    /// Turns the messages of the banner into text.
    pub words: &'a Words,
}

/// Lays out the banner and thinking ring before their view becomes visible.
pub struct Prepare<'a> {
    pub layer: &'a mut Layer,
    pub view: &'a PlayerView,
    pub words: &'a Words,
}

impl StateUpdate<Banner> for Prepare<'_> {
    type Output = ();

    fn apply(self, state: &mut Banner) -> (bool, ()) {
        if let Some(detail) = combat_banner(self.view) {
            self.layer.prepare(floats::STEP_BANNER, detail as u64, || {
                let words = self.words;
                Banner::view(state, Inputs { detail, words })
            });
        }
        if matches!(self.view.status, Status::Thinking) {
            self.layer
                .prepare(floats::THINKING, RING, view::thinking_ring);
        }
        (false, ())
    }
}

/// Samples the banner and thinking ring for the view shown at rest.
pub struct Draw<'a> {
    pub layer: &'a mut Layer,
    pub view: Option<&'a PlayerView>,
    pub latest: Option<&'a PlayerView>,
    pub now: u64,
    pub visible: bool,
    pub allow_thinking: bool,
    pub orb_scale: f32,
    pub tuning: Hud,
    /// The point the banner hangs from (`Table::combat_banner_point`), in logical points.
    pub hangs_from: Vec2,
}

impl StateUpdate<Banner> for Draw<'_> {
    type Output = bool;

    fn apply(self, state: &mut Banner) -> (bool, bool) {
        state.write(
            self.layer,
            self.view,
            self.latest,
            self.now,
            self.visible,
            self.allow_thinking,
            self.orb_scale,
            self.tuning,
            self.hangs_from,
        );
        (false, state.shown.is_some())
    }
}

/// The step banner `view` calls for during combat, as the web's `combatBanner`: its detail, by
/// index in `DETAILS`.
#[must_use]
pub fn combat_banner(view: &PlayerView) -> Option<usize> {
    let kind = match &view.status {
        Status::Deciding { decision } => Some(decision.kind),
        _ => None,
    };
    let fighting =
        (view.objects.iter()).any(|object| matches!(object.combat, Some(Combat::Attacking { .. })));
    match (kind, view.turn.step) {
        (Some(Kind::Attacker | Kind::AttackTarget), _) => Some(0),
        (Some(Kind::Blocker | Kind::BlockTarget), _) => Some(1),
        _ if !fighting => None,
        (_, Step::DeclareAttackers) => Some(2),
        (_, Step::DeclareBlockers) => Some(3),
        (_, Step::FirstStrikeDamage | Step::CombatDamage) => Some(4),
        _ => None,
    }
}

/// The words of the banner `combat_banner` calls `detail`: its title and its detail.
#[must_use]
pub fn words(detail: usize) -> (Msg, Msg) {
    (
        Msg::hud_banner_combat(),
        DETAILS[detail.min(DETAILS.len() - 1)](),
    )
}

impl Banner {
    /// The table time at which the visible banner must be taken down.
    #[must_use]
    pub fn hide_at(&self, tuning: Hud) -> Option<u64> {
        self.shown
            .and(self.wanted)
            .map(|(_, since)| since.saturating_add(tuning.banner_ns()))
    }

    /// Whether the thinking indicator is currently shown and moving.
    #[must_use]
    pub fn thinking(&self) -> bool {
        self.thinking_since.is_some()
    }

    /// Draws the Enhanced thinking indicator while its float is shown.
    pub fn draw_thinking(
        &self,
        table: &Table,
        plane: &ScreenPlane,
        now: u64,
        builder: &mut FrameBuilder<'_>,
    ) {
        let Some(since) = self
            .thinking_since
            .filter(|_| builder.tier() == Tier::Enhanced)
        else {
            return;
        };
        // The shader measures the orbit in these same artwork units.
        let scale = table.layout().play.life.orb_scale;
        let width = size::COMET_ORBIT_WIDTH * scale;
        let height = size::COMET_ORBIT_HEIGHT * scale;
        let centre = table.life_centre(Side::OPPONENT)
            + Vec2::Y * thinking_offset(table.data().hud.thinking.gap, scale);
        let quad = Rect {
            x: centre.x - width / 2.0,
            y: centre.y - height / 2.0,
            width,
            height,
        };
        let elapsed = loop_time_s(now.saturating_sub(since));
        let draw = FrameDraw::vfx(
            plane.layer_transform(quad),
            [255; 4],
            Vfx::CometOrbit,
            [elapsed, 1.0, 0.0, height / width],
        );
        builder.draw_tier_only(Band::Glows, draw);
    }

    /// Whether the banner is up at `now`.
    #[must_use]
    fn up(&self, now: u64, duration: u64) -> bool {
        self.wanted
            .is_some_and(|(_, since)| now.saturating_sub(since) < duration)
    }

    /// Shows the banner and thinking ring for the view at rest at the given time while the table
    /// is visible. Lays nothing out and allocates nothing.
    #[expect(
        clippy::too_many_arguments,
        reason = "sampling inputs for banner and thinking floats"
    )]
    fn write(
        &mut self,
        layer: &mut Layer,
        view: Option<&PlayerView>,
        latest: Option<&PlayerView>,
        now: u64,
        visible: bool,
        allow_thinking: bool,
        orb_scale: f32,
        tuning: Hud,
        hangs_from: Vec2,
    ) {
        let wants = view.and_then(combat_banner);
        match (wants, self.wanted) {
            (Some(detail), Some((held, _))) if detail == held => {}
            (Some(detail), _) => self.wanted = Some((detail, now)),
            (None, _) => self.wanted = None,
        }
        let up = self.up(now, tuning.banner_ns());
        let drop = size::ORB_HEIGHT / 2.0 + size::ORB_BEZEL + tuning.banner_gap;
        let place = Rect {
            x: hangs_from.x - size::BANNER_WIDTH / 2.0,
            y: hangs_from.y + drop,
            width: size::BANNER_WIDTH,
            height: size::BANNER_HEIGHT,
        };
        // The opponent's life-change popup drifts down beside the banner's column. In a language
        // whose title is wide it would be drawn through the title, so the banner waits.
        let popup = layer.float_rect(floats::LIFE_CHANGE[index(Side::OPPONENT)]);
        let show = self
            .wanted
            .filter(|_| {
                visible
                    && up
                    && !layer.screen_text_meets(place)
                    && !layer.float_text_meets(floats::BANNER, place)
            })
            .filter(|&(detail, _)| {
                !popup.is_some_and(|popup| {
                    layer.prepared_text_meets(
                        floats::STEP_BANNER,
                        detail as u64,
                        Vec2::new(place.x, place.y),
                        popup,
                    )
                })
            })
            .map(|(detail, _)| detail);
        if show != self.shown {
            layer.show_prepared(floats::STEP_BANNER, show.map(|detail| detail as u64));
            self.shown = show;
        }
        if show.is_some() {
            layer.anchor_float(
                floats::STEP_BANNER,
                HudAnchor::CombatBanner.at(Vec2::ZERO, Vec2::new(0.5, 0.0), Vec2::Y * drop),
                FloatLook::default(),
            );
        }
        let thinking = visible
            && allow_thinking
            && !up
            && view.is_some_and(|view| matches!(view.status, Status::Thinking))
            && latest.is_some_and(|view| matches!(view.status, Status::Thinking));
        if thinking != self.thinking() {
            layer.show_prepared(floats::THINKING, thinking.then_some(RING));
            self.thinking_since = thinking.then_some(now);
        }
        if let Some(since) = self.thinking_since {
            let style = tuning.thinking;
            let elapsed = now.saturating_sub(since) as f32;
            let turns = (elapsed / style.turn_ns()).fract();
            let offset_y = thinking_offset(style.gap, orb_scale);
            layer.anchor_float(
                floats::THINKING,
                HudAnchor::Life(Side::OPPONENT).at(
                    Vec2::ZERO,
                    Vec2::new(0.5, 0.5),
                    Vec2::Y * offset_y,
                ),
                FloatLook {
                    scale: orb_scale,
                    icon_progress: turns,
                    ..FloatLook::default()
                },
            );
        }
    }
}

// The Baseline spinner and the comets are centred on the same point beneath the orb.
fn thinking_offset(gap: f32, scale: f32) -> f32 {
    (size::ORB_HEIGHT / 2.0 + size::ORB_BEZEL + gap + spinner::SIZE / 2.0) * scale
}
