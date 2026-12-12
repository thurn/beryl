//! The local light and the height of each menu surface follow the same clock.
//! Only time spent displaying the menu advances its reflections and dust.

use glam::Vec2;
use kit_base::atlas::Tier;
use kit_base::geometry::Rect;
use kit_base::geometry::plane::ScreenPlane;
use kit_base::paint::MenuSurface;
use kit_base::tokens::color;
use kit_frame::frame::{
    Band, Draw, ElementId, FrameBuilder, LAYER_ELEMENTS, MenuFace, MenuLight, StateBits,
};

use super::{light, particles::mix};

const MS: u64 = 1_000_000;
const PRESS: u64 = 72 * MS;
const RELEASE: u64 = 144 * MS;
const APPROACH: u64 = 120 * MS;
const FOLLOW: u64 = 52 * MS;
const FOCUS: u64 = 100 * MS;

#[expect(
    clippy::cast_precision_loss,
    reason = "At most twelve seconds of motion"
)]
fn seconds(nanos: u64) -> f32 {
    nanos as f32 / 1_000_000_000.0
}

/// A critically damped spring. Only retargeting changes the initial conditions,
/// so sampling intermediate frames cannot affect the result.
#[derive(Clone, Copy)]
struct Spring {
    from: f32,
    velocity: f32,
    goal: f32,
    start: u64,
    duration: u64,
}

impl Spring {
    fn at(goal: f32) -> Self {
        Self {
            from: goal,
            velocity: 0.0,
            goal,
            start: 0,
            duration: 0,
        }
    }

    fn sample(self, now: u64) -> (f32, f32) {
        let elapsed = now.saturating_sub(self.start);
        if elapsed >= self.duration {
            return (self.goal, 0.0);
        }
        // Ten time constants leave less than a thousandth of the displacement.
        // Velocity is in points per second, including across duration changes.
        let time = seconds(elapsed);
        let rate = 10.0 / seconds(self.duration);
        let delta = self.from - self.goal;
        let slope = self.velocity + rate * delta;
        let decay = (-rate * time).exp();
        (
            self.goal + (delta + slope * time) * decay,
            (self.velocity - slope * rate * time) * decay,
        )
    }

    fn follow(&mut self, goal: f32, now: u64, duration: u64) -> f32 {
        let (from, velocity) = self.sample(now);
        if self.goal.to_bits() != goal.to_bits() {
            *self = Self {
                from,
                velocity,
                goal,
                start: now,
                duration,
            };
        }
        from
    }
}

struct Reflection {
    x: Spring,
    y: Spring,
    intensity: Spring,
}

impl Reflection {
    fn at(light: MenuLight) -> Self {
        Self {
            x: Spring::at(light.position.x),
            y: Spring::at(light.position.y),
            intensity: Spring::at(light.intensity),
        }
    }

    fn follow(&mut self, goal: Option<MenuLight>, now: u64, duration: u64) -> MenuLight {
        let target = goal.unwrap_or(MenuLight {
            position: Vec2::new(self.x.goal, self.y.goal),
            intensity: 0.0,
        });
        MenuLight {
            position: Vec2::new(
                self.x.follow(target.position.x, now, duration),
                self.y.follow(target.position.y, now, duration),
            ),
            intensity: self
                .intensity
                .follow(target.intensity, now, duration)
                .clamp(0.0, 1.0),
        }
    }
}

/// Created when the menu opens. The frame's draw buffer holds the particle quads.
pub struct Motion {
    previous: Option<u64>,
    elapsed: u64,
    heights: Vec<(ElementId, Spring)>,
    reflection: Option<Reflection>,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            previous: None,
            elapsed: 0,
            heights: Vec::with_capacity(LAYER_ELEMENTS),
            reflection: None,
        }
    }
}

impl Motion {
    /// Forget the last tick even if the host sends no frame while suspended.
    pub fn pause(&mut self) {
        self.previous = None;
        self.heights.clear();
        self.reflection = None;
    }

    /// Sample the resolved surfaces and draw dust where the text leaves space.
    pub fn write(
        &mut self,
        now: u64,
        pointer: Option<Vec2>,
        focus: Option<ElementId>,
        plane: &ScreenPlane,
        builder: &mut FrameBuilder<'_>,
    ) {
        let Some(panel) = builder
            .menu_faces_mut()
            .iter()
            .find(|face| face.material == MenuSurface::Panel)
        else {
            self.pause();
            return;
        };
        let (rect, opacity, seed) = (panel.rect, panel.opacity, panel.id.0);
        let reduced = builder.reduced_motion();
        if reduced {
            self.pause();
        } else {
            if let Some(previous) = self.previous.replace(now) {
                self.elapsed = self.elapsed.saturating_add(now.saturating_sub(previous));
            }
            builder.animate_ambient();
        }
        let position = match focus {
            Some(id) => builder.menu_center(id),
            None => pointer,
        };
        let mut intensity = if focus.is_some() { 0.7 } else { 0.35 };
        let faces = builder.menu_faces_mut();
        for (index, face) in faces.iter_mut().enumerate() {
            let (offset, duration) = response(face);
            let rise = if reduced {
                offset
            } else {
                face.glint = glint(face.id.0, self.elapsed);
                let height = self.height(index, face.id, offset);
                height.follow(offset, now, duration)
            };
            // Both pages keep their layout. The outgoing surfaces recede as
            // they fade and the incoming ones rise from the panel.
            face.elevation = (face.elevation + rise).max(0.0) * face.opacity;
            if face.state.has(StateBits::HELD) {
                intensity = 1.0;
            } else if face.state.has(StateBits::HOVERED) {
                intensity = f32::max(intensity, 0.7);
            }
        }
        self.heights.truncate(faces.len());
        let target = position.map(|position| MenuLight {
            position,
            intensity,
        });
        if let Some(light) = target {
            self.reflection.get_or_insert_with(|| Reflection::at(light));
        }
        if let Some(reflection) = &mut self.reflection {
            let duration = if focus.is_some() { FOCUS } else { FOLLOW };
            let light = reflection.follow(target, now, duration);
            if light.intensity > 0.0 {
                builder.menu_light(light);
            } else {
                self.reflection = None;
            }
        }
        if !reduced {
            dust(builder, plane, rect, opacity, seed, self.elapsed);
        }
    }

    /// Usually the retained layout produces the previous order. When it
    /// changes, match by identity so a new row cannot inherit another's press.
    fn height(&mut self, index: usize, id: ElementId, initial: f32) -> &mut Spring {
        if let Some(at) = self.heights[index..].iter().position(|(key, _)| *key == id) {
            self.heights.swap(index, index + at);
        } else {
            self.heights.push((id, Spring::at(initial)));
            let last = self.heights.len() - 1;
            self.heights.swap(index, last);
        }
        &mut self.heights[index].1
    }
}

fn response(face: &MenuFace) -> (f32, u64) {
    if !matches!(face.material, MenuSurface::Button | MenuSurface::Field)
        || face.state.has(StateBits::DISABLED)
        || face.state.has(StateBits::PASSES)
    {
        (0.0, RELEASE)
    } else if face.state.has(StateBits::HELD) {
        (-1.0, PRESS)
    } else if face.focus_visible || face.state.has(StateBits::HOVERED) {
        (1.0, APPROACH)
    } else {
        (0.0, RELEASE)
    }
}

fn phase(seed: u32, elapsed: u64, period_ms: u32) -> f32 {
    let period = u64::from(period_ms) * MS;
    let offset = u64::from(mix(seed) % period_ms) * MS;
    seconds((elapsed % period + offset) % period)
}

fn glint(seed: u32, elapsed: u64) -> f32 {
    let time = phase(seed, elapsed, 6_000 + mix(seed ^ 1) % 6_000);
    if time < 1.0 { time } else { -1.0 }
}

fn unit(seed: u32) -> f32 {
    f32::from(mix(seed).to_le_bytes()[0]) / 255.0
}

fn dust(
    builder: &mut FrameBuilder<'_>,
    plane: &ScreenPlane,
    panel: Rect,
    opacity: f32,
    seed: u32,
    elapsed: u64,
) {
    let count = if builder.tier() == Tier::Enhanced {
        22
    } else {
        8
    };
    builder.clear_owner();
    for i in 0..count {
        let key = mix(seed ^ i);
        let life = 3_000 + mix(key) % 4_000;
        let age = phase(key ^ 1, elapsed, life) / seconds(u64::from(life) * MS);
        let depth = unit(key ^ 2);
        let size = 1.3 + 2.0 * depth;
        let drift = (age - 0.5) * (unit(key ^ 3) - 0.5);
        let rect = Rect {
            x: panel.x + panel.width * (0.05 + unit(key ^ 4) * 0.90 + drift * 0.08),
            y: panel.y + panel.height * (0.12 + unit(key ^ 5) * 0.76 + (0.5 - age) * 0.15),
            width: size,
            height: size,
        };
        // Keep even a mote's soft edge away from letters and popup content.
        if builder
            .written_lines()
            .any(|(line, _)| near(rect, line.rect))
            || builder
                .menu_faces_mut()
                .iter()
                .any(|face| face.material == MenuSurface::Popup && near(rect, face.rect))
        {
            continue;
        }
        let alpha = opacity * (0.24 + depth * 0.43) * (age * std::f32::consts::PI).sin();
        let color = if i % 3 == 0 {
            color::AMETHYST_GLOW
        } else {
            color::AMETHYST_HEADING
        };
        let dot = Draw::panel(
            plane.layer_transform(rect),
            light::fade(color, alpha),
            [0; 4],
            Vec2::splat(size),
            size * 0.5,
            0.0,
        );
        if i < 8 {
            builder.draw(Band::Layer, dot);
        } else {
            builder.draw_tier_only(Band::Layer, dot);
        }
    }
}

fn near(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width + 4.0
        && b.x < a.x + a.width + 4.0
        && a.y < b.y + b.height + 4.0
        && b.y < a.y + a.height + 4.0
}
