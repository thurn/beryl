//! Plays timed effect layers on table subjects, surfaces and prepared text.
//! The host supplies the definitions. Script playback supplies the anchor and clock.

pub mod card;
pub mod edge;
pub mod fade;
pub mod light;
pub mod line_vfx;
pub mod menu;
pub mod particles;
mod player;
pub mod preview;
pub mod shake;
pub mod vfx;

pub use player::{NumberLook, TextLook, text};

use std::sync::Arc;

use glam::{Vec2, Vec3};
use kit_frame::frame::{EffectTarget, FrameBuilder};

use kit_base::data::effect::{Definition, Effects, SettleKind, SubjectColors};
use kit_base::pose::{Curve, Pose};

/// Where something is, how large, and what colors it has, for the light and VFX drawn to or on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    pub pose: Pose,
    /// Half its width and height, in millimetres. A player's anchor is a point.
    pub half: Vec2,
    /// Subject card colors for `"tint": "subject_colors"` layers.
    pub colors: SubjectColors,
    /// Size and air/ground variant for the landing effect.
    pub settle: SettleKind,
    /// Whether the subject uses layers marked `"emphasized_only"`.
    pub emphasized: bool,
}

impl Reach {
    /// Geometry with no subject tint or emphasis and the default landing size.
    #[must_use]
    pub const fn plain(pose: Pose, half: Vec2) -> Self {
        Self {
            pose,
            half,
            colors: SubjectColors::NONE,
            settle: SettleKind::Small,
            emphasized: false,
        }
    }
}

/// Writes the effects that draw in table space, using the subject's current or earlier pose.
pub fn write(
    effects: &Effects,
    runs: &[EffectRun],
    now: u64,
    reach: impl Fn(EffectTarget, u64) -> Option<Reach>,
    (eye, scale): (Vec3, f32),
    builder: &mut FrameBuilder<'_>,
) {
    write_lights(effects, runs, now, reach, eye, builder);
    shake::write(runs, now, scale, builder);
}

/// Writes table-space effects when the caller has already applied the frame's shake.
pub fn write_lights(
    effects: &Effects,
    runs: &[EffectRun],
    now: u64,
    reach: impl Fn(EffectTarget, u64) -> Option<Reach>,
    eye: Vec3,
    builder: &mut FrameBuilder<'_>,
) {
    light::write(effects, runs, now, &reach, eye, builder);
    particles::write(effects, runs, now, |subject| reach(subject, 0), builder);
}

/// One effect played on `on`, from `start` for `duration` along `curve`, in nanoseconds since
/// the client started once the show holds it. `step` is the number of the step that wrote it.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectRun {
    pub definition: Arc<Definition>,
    pub on: EffectTarget,
    /// Whether light expands from an anchor point instead of following a surface.
    pub on_point: bool,
    /// Seed for particle emitters. A run with no seed emits no particles.
    pub particle_seed: Option<u32>,
    /// Optional tint colors carried by the run. With no override the subject supplies them.
    pub colors: Option<SubjectColors>,
    /// What the run is drawn in the colors of, where that is not what it is on: the flash a bolt
    /// makes on the permanent it destroys is in the colors of the spell that fired it. `colors`,
    /// where given, comes first.
    pub tinted_by: Option<EffectTarget>,
    /// The number the step carries, which chooses among layers with a `for_amount` range: the
    /// damage a blow or a streak deals. `None` plays only the layers with no range.
    pub amount: Option<u32>,
    pub start: u64,
    pub duration: u64,
    pub curve: Curve,
    pub step: usize,
}

impl EffectRun {
    /// The fraction of the run elapsed at this time, from its start until its end.
    #[must_use]
    pub fn elapsed(&self, now: u64) -> Option<f32> {
        let past = now.checked_sub(self.start)?;
        if past >= self.duration {
            return None;
        }
        #[expect(
            clippy::cast_precision_loss,
            reason = "a subsecond clock normalized to 0–1"
        )]
        let fraction = past as f32 / self.duration as f32;
        Some(fraction)
    }

    /// Runs one effect on the preview's single surface, using the same drawing code as play.
    fn preview(definition: Arc<Definition>, duration: u64) -> Self {
        Self {
            definition,
            on: EffectTarget::Label("preview"),
            on_point: false,
            particle_seed: Some(0),
            colors: None,
            tinted_by: None,
            amount: None,
            start: 0,
            duration,
            curve: Curve::LINEAR,
            step: 0,
        }
    }
}
