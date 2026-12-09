//! How the frame loop chooses the tier and the display's rate: the tier the app chose before
//! the first frame, the rate rule that steps the rate and the tier down and back up, and a
//! change of the graphics setting during play (docs/vellum-3d.md, "Choosing a tier").

use kit_ui::input::Input as DeviceInput;

use app_client::Input;
use app_client::settings::Graphics;
use kit_ui::input::Tier;

use super::{FrameLoop, Ticks};
use crate::rate::{Paced, RateRule, Shown, Step, Thresholds};
use crate::timing::{PacingChange, Timing, elapsed};

/// The tier a host starts the client in, as the app chose it before the first frame
/// (docs/vellum-3d.md, "Choosing a tier"), and what the frame loop needs to change it when the
/// player changes the setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chosen {
    /// How the player asked for the tier to be chosen.
    graphics: Graphics,
    /// The tier the client starts in.
    tier: Tier,
    /// Whether the renderer can draw the Enhanced tier (`Renderer::enhanced_available`).
    enhanced_available: bool,
}

impl Chosen {
    /// The Baseline tier, chosen automatically on a renderer without Enhanced: what a host
    /// whose app chose nothing starts in.
    pub const BASELINE: Self = Self::new(Graphics::Automatic, false, Tier::Baseline);

    /// Resolves the graphics preference against the renderer's capability. `automatic` is
    /// the tier the host's startup policy selects when the player leaves the choice to it.
    #[must_use]
    pub const fn new(graphics: Graphics, enhanced_available: bool, automatic: Tier) -> Self {
        let requested = match graphics {
            Graphics::Automatic => automatic,
            Graphics::Baseline => Tier::Baseline,
            Graphics::Enhanced => Tier::Enhanced,
        };
        Self {
            graphics,
            tier: if enhanced_available {
                requested
            } else {
                Tier::Baseline
            },
            enhanced_available,
        }
    }

    /// The tier the client will start in.
    #[must_use]
    pub const fn tier(self) -> Tier {
        self.tier
    }
}

fn may_drop_tier(graphics: Graphics, tier: Tier) -> bool {
    graphics == Graphics::Automatic && tier == Tier::Enhanced
}

impl<T: Ticks> FrameLoop<T> {
    /// Starts the loop with `chosen` at `display_hz`, the display's rate. The rate
    /// rule may step down and back up, and drops an automatically chosen Enhanced tier first.
    #[must_use]
    pub fn paced(self, display_hz: f32, chosen: Chosen) -> Self {
        let thresholds = self.client.data().frame_rate;
        self.paced_by(display_hz, chosen, thresholds)
    }

    /// Starts the loop with `chosen` on a fixed-rate display. The rule can still drop an
    /// automatically chosen Enhanced tier. The rate stays at `hz`.
    #[must_use]
    pub fn fixed_at(self, hz: f32, chosen: Chosen) -> Self {
        let thresholds = Thresholds {
            lowest_hz: hz.round() as usize,
            ..self.client.data().frame_rate
        };
        self.paced_by(hz, chosen, thresholds)
    }

    fn paced_by(mut self, hz: f32, chosen: Chosen, thresholds: Thresholds) -> Self {
        self.fps_limit = self.client.fps_limit_setting();
        let rule = RateRule::new(
            hz,
            super::limit::ceiling(self.fps_limit),
            may_drop_tier(chosen.graphics, chosen.tier),
            thresholds,
        );
        self.hz = rule.hz();
        self.ticks.set_rate(rule.hz());
        self.rate = Some(rule);
        self.graphics = chosen.graphics;
        self.enhanced_available = chosen.enhanced_available;
        self.client
            .set_enhanced_available(chosen.enhanced_available);
        self.client
            .handle(Input::Device(DeviceInput::Tier(chosen.tier)));
        self
    }

    /// Carries out a move of the window to a display of `display_hz`, or a change of the
    /// display's mode: the rate rule starts again at the new display's rate, and the ticks
    /// are asked for the rate it chooses. A loop with no rate rule ignores it.
    pub fn set_display_hz(&mut self, display_hz: f32) {
        let Some(rule) = &mut self.rate else {
            return;
        };
        let previous = self.hz;
        self.hz = rule.set_display_hz(display_hz);
        self.ticks.set_rate(self.hz);
        // Not the rule's own step, so it carries no measurements.
        self.note_change(previous, self.client.tier(), None);
    }

    /// The display's rate the rate rule counts against: the most it asks the ticks for.
    /// `None` before the loop is paced.
    #[must_use]
    pub fn display_hz(&self) -> Option<f32> {
        self.rate.as_ref().map(RateRule::display_hz)
    }

    /// The rate the loop asks the ticks for now, in frames a second.
    #[must_use]
    pub fn hz(&self) -> f32 {
        self.hz
    }

    /// Carries out a change of how the tier is chosen during play, with no new measurement
    /// (docs/vellum-3d.md, "Choosing a tier"): Baseline draws Baseline; Enhanced draws Enhanced
    /// where the renderer has it, and never drops; Automatic keeps the tier, and lets it drop
    /// if it is Enhanced.
    pub(super) fn set_graphics(&mut self, graphics: Graphics) {
        let previous = self.client.tier();
        self.graphics = graphics;
        match graphics {
            Graphics::Baseline => self
                .client
                .handle(Input::Device(DeviceInput::Tier(Tier::Baseline))),
            Graphics::Enhanced if self.enhanced_available => {
                self.client
                    .handle(Input::Device(DeviceInput::Tier(Tier::Enhanced)));
            }
            Graphics::Enhanced | Graphics::Automatic => {}
        }
        if let Some(rule) = &mut self.rate {
            rule.set_tier_can_drop(may_drop_tier(graphics, self.client.tier()));
        }
        if previous != self.client.tier() {
            self.note_change(self.hz, previous, None);
        }
    }

    pub(super) fn note_change(
        &mut self,
        hz: f32,
        tier: Tier,
        adaptive: Option<crate::rate::Decision>,
    ) {
        if let Some(epoch) = self.timing_epoch {
            self.note_timing(&Timing::Change(PacingChange {
                at_ns: elapsed(epoch),
                previous_hz: hz,
                new_hz: self.hz,
                previous_tier: tier.into(),
                new_tier: self.client.tier().into(),
                adaptive,
            }));
        }
    }

    /// Feeds an animating frame to the rate rule, and carries out the step it returns: a
    /// tier for the client, a rate for the ticks.
    pub(super) fn pace(
        &mut self,
        since_last: Option<u64>,
        client: u64,
        shown: Option<Shown>,
    ) -> Option<Step> {
        let work = client + shown.map_or(0, |shown| shown.work());
        let total = work + shown.map_or(0, |shown| shown.waited);
        let (previous, previous_work) = std::mem::replace(&mut self.previous, (total, work));
        let rule = self.rate.as_mut()?;
        let gap = since_last?;
        let step = rule.frame(Paced {
            gap,
            work,
            previous,
            previous_work,
            gpu: self.gpu,
        })?;
        let decision = rule.decision();
        let previous = (self.hz, self.client.tier());
        match step {
            Step::Baseline => self
                .client
                .handle(Input::Device(DeviceInput::Tier(Tier::Baseline))),
            Step::Rate(hz) => {
                self.hz = hz;
                self.ticks.set_rate(hz);
            }
        }
        self.note_change(previous.0, previous.1, decision);
        Some(step)
    }
}
