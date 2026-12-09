//! Composes a scene, including any inset, into the drawable or capture target.

use kit_base::geometry::Rect;
use kit_frame::frame::{Frame, Inset};

use super::{Drawn, Renderer};
use crate::scale::{self, SceneSize, Upscale};

#[derive(Clone, Copy)]
pub(super) enum FinalPass<'a> {
    Direct,
    Upscale(&'a wgpu::TextureView),
    /// The inset and upscale follow. Keep their queries in this frame.
    Defer,
}

impl Renderer {
    /// The share of the output's width and height to rasterize. The output still gets a
    /// full-size image and frame geometry still uses its display pixel coordinates.
    pub fn set_render_scale(&mut self, percent: u32) {
        let percent = percent.clamp(1, scale::FULL);
        if percent == self.render_scale {
            return;
        }
        self.render_scale = percent;
        if percent == scale::FULL
            && let Some(upscale) = &mut self.upscale
        {
            upscale.blit.discard_target();
        }
    }

    pub(crate) fn scene_size(&self, display: [u32; 2]) -> SceneSize {
        SceneSize::new(display, self.render_scale)
    }

    /// The dimensions the scene uses before it is fitted to its output.
    #[must_use]
    pub fn raster_size(&self, output: [u32; 2]) -> [u32; 2] {
        self.scene_size(output).raster
    }

    /// Draws `frame` into the final `view`, cleared to black first, with
    /// the card meshes already built at the frame's card size (`fit_card_mesh`) and its uniforms
    /// and records already written (`write_scene`, which returned `kept`):
    /// in the Enhanced tier when the frame is in it and this renderer can draw it, and in
    /// Baseline otherwise. A `kept` of `None`, a device lost while writing, draws nothing.
    pub(crate) fn render_view(
        &mut self,
        frame: &Frame,
        kept: Option<u32>,
        view: &wgpu::TextureView,
        size: SceneSize,
        timing: Option<(&crate::GpuTimer, u64, &mut Option<u32>)>,
    ) -> Drawn {
        let Some(kept) = kept else {
            // The device was lost; the host makes a new renderer when it notices.
            return Drawn::default();
        };
        let scaled = size.raster != size.display;
        let target = scaled.then(|| {
            let upscale = self
                .upscale
                .get_or_insert_with(|| Upscale::new(&self.device, self.format));
            upscale
                .blit
                .target(&self.device, self.format, size.raster, &upscale.sampler)
        });
        let scene = target.as_ref().unwrap_or(view);
        let last = match (scaled, frame.inset.is_some()) {
            (false, _) => FinalPass::Direct,
            (true, false) => FinalPass::Upscale(view),
            (true, true) => FinalPass::Defer,
        };
        let mut drawn = self.encode_scene(frame, kept, scene, size, timing, last);
        if let Some(inset) = &frame.inset {
            let inside = self.render_inset(inset, size, last);
            if inside.is_some() || scaled {
                let mut encoder = self
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                if let Some((viewport, inset_drawn)) = inside {
                    self.inset.blit.paint(
                        &mut encoder,
                        scene,
                        Some(viewport),
                        self.counter.as_ref().filter(|_| scaled),
                    );
                    drawn.draw_calls += inset_drawn.draw_calls + 1;
                }
                if scaled {
                    self.encode_upscale(&mut encoder, view);
                    if let Some(counter) = &self.counter {
                        counter.resolve(&mut encoder);
                    }
                    drawn.draw_calls += 1;
                }
                self.queue.submit([encoder.finish()]);
            }
        }
        drawn
    }

    fn render_inset(
        &mut self,
        inset: &Inset,
        outer_size: SceneSize,
        last: FinalPass<'_>,
    ) -> Option<(Rect, Drawn)> {
        let [width, height] = outer_size.raster;
        let mut viewport = outer_size.rect(inset.viewport);
        viewport.x = viewport.x.clamp(0.0, width as f32);
        viewport.y = viewport.y.clamp(0.0, height as f32);
        viewport.width = viewport.width.min(width as f32 - viewport.x);
        viewport.height = viewport.height.min(height as f32 - viewport.y);
        if viewport.width < 1.0 || viewport.height < 1.0 {
            return None;
        }
        let limit = self.device.limits().max_texture_dimension_2d;
        let pixels = |points: f32| ((points * inset.scale).round().max(1.0) as u32).min(limit);
        let display = [inset.size.width, inset.size.height].map(pixels);
        let size = SceneSize::new(display, self.render_scale);
        let target = self
            .inset
            .blit
            .target(&self.device, self.format, size.raster, &self.sampler);
        self.fit_card_mesh(inset.frame.card);
        let kept = self.write_scene(&inset.frame, size)?;
        std::mem::swap(&mut self.depth, &mut self.inset.depth);
        let drawn = self.encode_scene(&inset.frame, kept, &target, size, None, last);
        std::mem::swap(&mut self.depth, &mut self.inset.depth);
        Some((viewport, drawn))
    }

    pub(super) fn encode_upscale(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
    ) {
        self.upscale.as_ref().expect("upscale pipeline").blit.paint(
            encoder,
            output,
            None,
            self.counter.as_ref(),
        );
    }
}
