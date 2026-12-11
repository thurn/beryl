//! The glows on a player's life orb that say whose turn it is, when combat is on, and who must
//! decide, after MTG Arena's avatar frame.
//!
//! In Arena the active player's avatar frame glows for the whole turn, orange on the viewer's
//! side and blue on the opponent's (`UrGalw_f35w` at 19:24.5 and 19:57.5). While combat lasts
//! the glow grows spikes along the frame's arms (20:53.5); Vellum heats its own rim instead,
//! because a player found the spikes cartoony (UI Conventions exception 10). While a player
//! must decide, rays of pale gold fan up from behind their avatar and stay until they act
//! (19:26.0, 19:58.5). The three are UI sprites in Arena (`Player_TurnFrame`, `Player_CombatFrame` and
//! `Player_DecisionGlow` in `Atlas_Duel_PlayerTurnGlows`).
//!
//! The Enhanced tier draws `Vfx::TurnFrame` (style 1 heats the rim for combat) and
//! `Vfx::DecisionGlow` behind the orb, in the Glows band so they bloom. The Baseline tier already shows the turn on
//! the orb's art (the active player's flare, `art::orb`), so it adds only a pale gold burst of
//! rays behind the orb of the player who must decide (the `BURST` sprite, no new texture
//! sample), and no combat heat: it would need a frame-by-frame sweep the Baseline tier
//! does not draw.
//!
//! The opponent's decision glow stays behind their orb while the AI thinking indicator
//! is visible beneath it.

use std::cell::Cell;

use game_table::table::Table;
use glam::Vec2;
use kit_base::atlas::Tier;
use kit_base::data::effect::Vfx;
use kit_base::data::hud::AvatarGlow as Tuning;
use kit_base::geometry::Rect;
use kit_base::geometry::plane::ScreenPlane;
use kit_frame::frame::{Band, Draw, FrameBuilder, sprites};
use kit_fx::effects::fade::Fade;
use kit_fx::effects::vfx::loop_time_s;
use kit_scene::{Context, Feature};
use kit_ui::element::{Element, FloatId};
use std::convert::Infallible;
use vellum_protocol::protocol::{PlayerView, Side, Status, Step};

use crate::art::orb;

mod defeat;
mod protection;

/// The glows wanted on one seat's orb in a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Wanted {
    turn: bool,
    combat: bool,
    decision: bool,
}

impl Wanted {
    /// What `side`'s orb wears in `view`, the view the table shows. `latest` is the newest view
    /// the client holds: a decision glow waits until both agree that the player must act, so it
    /// does not flash on for a view that a script is still leading to.
    fn of(side: Side, view: &PlayerView, latest: Option<&PlayerView>) -> Self {
        let turn = view.turn.active == side;
        let combat = turn
            && matches!(
                view.turn.step,
                Step::BeginningOfCombat
                    | Step::DeclareAttackers
                    | Step::DeclareBlockers
                    | Step::FirstStrikeDamage
                    | Step::CombatDamage
                    | Step::EndOfCombat
            );
        let decides = |view: &PlayerView| {
            matches!(
                (side, &view.status),
                (Side::YOU, Status::Deciding { .. }) | (Side::OPPONENT, Status::Thinking)
            )
        };
        Self {
            turn,
            combat,
            decision: decides(view) && latest.is_some_and(decides),
        }
    }
}

/// The fades of each seat's glows (index 0 the viewer's, 1 the opponent's). Drawing reads the
/// client without changing it, so they are kept in cells.
#[derive(Clone, Debug, Default)]
pub struct AvatarGlows {
    // Each glow reverses its fade when its desired state changes.
    turn: [Cell<Fade>; 2],
    combat: [Cell<Fade>; 2],
    decision: [Cell<Fade>; 2],
    protection: protection::Shields,
    defeat: defeat::Darkened,
}

/// The glows are drawn straight into the frame, not laid out: the feature holds their fades and
/// owns no float.
impl Feature for AvatarGlows {
    const SOURCE: &'static str = file!();

    type State = Self;
    type Message = Infallible;
    type Inputs<'a> = ();
    type ViewKey = ();
    type Command = Infallible;
    type Request = Infallible;

    fn update(
        _: &mut Self,
        message: &Infallible,
        _: &mut Context<'_, Infallible, Infallible>,
    ) -> bool {
        match *message {}
    }

    fn view_key(_: &Self, (): &()) {}

    fn view(_: &Self, (): ()) -> Element {
        kit_ui::element::holder()
    }
}

impl super::FloatFeature for AvatarGlows {
    fn floats() -> impl Iterator<Item = FloatId> {
        std::iter::empty()
    }
}

/// What the glows are drawn from in one frame.
pub struct Draws<'a> {
    pub table: &'a Table,
    pub plane: &'a ScreenPlane,
    /// The view the table shows, and the newest view the client holds.
    pub view: Option<&'a PlayerView>,
    pub latest: Option<&'a PlayerView>,
    pub now: u64,
    /// Whether the orbs are on screen and undimmed: false at a manual table, during the
    /// opening, and wherever the HUD is hidden.
    pub shown: bool,
    /// How dark each seat's orb has gone for losing the game
    /// ([`AvatarGlows::defeat_levels`]). A darkened orb wears no glow.
    pub defeated: [f32; 2],
}

impl AvatarGlows {
    /// How dark each seat's orb has gone for losing the game, from 0 to 1 (index 0 the
    /// viewer's, 1 the opponent's), from the view the table shows at rest, the newest view the
    /// client holds, and the spans the table shows (`defeat`).
    #[must_use]
    pub fn defeat_levels(
        &self,
        views: (Option<&PlayerView>, Option<&PlayerView>),
        lit: &game_play::light::Lit,
        now: u64,
        tuning: &Tuning,
    ) -> [f32; 2] {
        self.defeat.levels(views, lit, now, tuning)
    }

    /// Writes each orb's glows for this frame.
    pub fn write(&self, input: &Draws<'_>, builder: &mut FrameBuilder<'_>) {
        let tuning = input.table.data().hud.avatar_glow;
        let times = (tuning.fade_in_ms * 1e6, tuning.fade_out_ms * 1e6);
        let units = input.table.layout().play.life.orb_scale;
        for (index, side) in [Side::YOU, Side::OPPONENT].into_iter().enumerate() {
            // The phone pager draws an opponent's badge, with a ring of its own, in place of
            // their orb (`players::badge`).
            if side != Side::YOU && input.table.layout().pager.is_some() {
                continue;
            }
            let wanted = (input
                .view
                .filter(|_| input.shown && input.defeated[index] <= 0.0))
            .map(|view| Wanted::of(side, view, input.latest))
            .unwrap_or_default();
            let mut levels = [0.0; 3];
            for ((cells, want), level) in [
                (&self.turn, wanted.turn),
                (&self.combat, wanted.combat),
                (&self.decision, wanted.decision),
            ]
            .into_iter()
            .zip(&mut levels)
            {
                let fade = cells[index].get().update(want, input.now, times);
                cells[index].set(fade);
                *level = fade.level(input.now, times);
            }
            let face = input.table.life_centre(side) + Vec2::Y * orb::face_offset(side) * units;
            let decision = self.decision[index].get();
            let seat = Seat {
                side,
                face,
                units,
                levels,
                decision_since: decision.since,
                decision_on: decision.on,
            };
            seat.write(&tuning, input, builder);
        }
        self.protection.write(input, builder);
        defeat::write(input, builder);
    }
}

/// One seat's orb and how strong each of its glows is (turn, combat, decision).
struct Seat {
    side: Side,
    face: Vec2,
    units: f32,
    levels: [f32; 3],
    decision_since: u64,
    /// Whether the decision glow is wanted now. The Baseline tier draws it at full strength or
    /// not at all: a fade there would ask for frames that nothing else in the Baseline tier
    /// asks for, and without them it could stop part way.
    decision_on: bool,
}

impl Seat {
    fn write(&self, tuning: &Tuning, input: &Draws<'_>, builder: &mut FrameBuilder<'_>) {
        let [turn, combat, decision] = self.levels;
        let place = |centre: Vec2, size: Vec2| {
            let size = size * self.units;
            let rect = Rect {
                x: centre.x - size.x / 2.0,
                y: centre.y - size.y / 2.0,
                width: size.x,
                height: size.y,
            };
            input.plane.layer_transform(rect)
        };
        let reduced = builder.reduced_motion();
        let time_s = if reduced { 0.0 } else { loop_time_s(input.now) };
        let decision_centre = self.face - Vec2::Y * tuning.decision_rise * self.units;
        if builder.tier() != Tier::Enhanced {
            if self.decision_on {
                let size = Vec2::splat(2.0 * orb::CORE_RX * tuning.burst_size);
                let tint = faded(tuning.decision_tint, tuning.burst_opacity);
                let draw = Draw::glow(place(self.face, size), tint, sprites::BURST, 0.0);
                builder.draw_tier_only(Band::Glows, draw);
            }
            return;
        }
        if decision > 0.0 {
            let size = Vec2::from(tuning.decision_size);
            // Seconds since the glow came on, for its opening flare; past a second or so the
            // flare is gone, so the age's precision no longer matters.
            #[expect(
                clippy::cast_precision_loss,
                reason = "an age in nanoseconds; only its first second needs precision"
            )]
            let intro = if reduced {
                // The shader’s opening flare has completely faded at this age.
                f32::MAX
            } else {
                input.now.saturating_sub(self.decision_since) as f32 / 1e9
            };
            let draw = Draw::vfx(
                place(decision_centre, size),
                tuning.decision_tint,
                Vfx::DecisionGlow,
                [time_s, decision, intro, size.y / size.x],
            );
            draw_glow(builder, draw, reduced);
        }
        let frame = turn.max(combat);
        if frame > 0.0 {
            let size = Vec2::from(tuning.turn_size);
            let tint = tuning.turn_tints[usize::from(self.side == Side::OPPONENT)];
            // The style says whether the rim is heated for combat; how strongly rides in the
            // seed's place, which this loop has no other use for.
            let style = u8::from(combat > 0.0);
            let draw = Draw::vfx_styled(
                place(self.face, size),
                tint,
                Vfx::TurnFrame,
                style,
                [time_s, frame, combat, size.y / size.x],
            );
            draw_glow(builder, draw, reduced);
        }
    }
}

/// `tint` with its alpha scaled by `opacity`.
fn faded([red, green, blue, alpha]: [u8; 4], opacity: f32) -> [u8; 4] {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a share of a byte, clamped to 0 to 255"
    )]
    let alpha = (f32::from(alpha) * opacity.clamp(0.0, 1.0)).round() as u8;
    [red, green, blue, alpha]
}

/// Draws a static glow without requesting ambient display ticks.
fn draw_glow(builder: &mut FrameBuilder<'_>, draw: Draw, reduced: bool) {
    if reduced {
        builder.draw_frozen_vfx(Band::Glows, draw);
    } else {
        builder.draw(Band::Glows, draw);
    }
}
