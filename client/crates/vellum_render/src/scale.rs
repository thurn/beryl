//! Relates the display pixels used by the frame to the pixels rasterized by the renderer.

use glam::Vec2;
use kit_base::geometry::Rect;
use kit_frame::frame::Backdrop;

use crate::blit::Blit;

pub(crate) const FULL: u32 = 100;

/// The frame's display pixel coordinates and the target it is rasterized into.
#[derive(Clone, Copy)]
pub(crate) struct SceneSize {
    pub(crate) display: [u32; 2],
    pub(crate) raster: [u32; 2],
}

impl SceneSize {
    pub(crate) fn new(display: [u32; 2], percent: u32) -> Self {
        if percent == FULL {
            return Self {
                display,
                raster: display,
            };
        }
        let raster = display.map(|pixels| {
            ((u64::from(pixels) * u64::from(percent) + u64::from(FULL / 2)) / u64::from(FULL))
                .max(1) as u32
        });
        Self { display, raster }
    }

    pub(crate) fn raster_per_display(self) -> Vec2 {
        Vec2::from_array(self.raster.map(|n| n as f32))
            / Vec2::from_array(self.display.map(|n| n as f32))
    }

    pub(crate) fn rect(self, rect: Rect) -> Rect {
        let ratio = self.raster_per_display();
        Rect {
            x: rect.x * ratio.x,
            y: rect.y * ratio.y,
            width: rect.width * ratio.x,
            height: rect.height * ratio.y,
        }
    }

    pub(crate) fn backdrop(self, mut backdrop: Backdrop) -> Backdrop {
        let ratio = self.raster_per_display().x;
        backdrop.blur *= ratio;
        if let Some(panel) = &mut backdrop.panel {
            panel.rect = self.rect(panel.rect);
            panel.clip = self.rect(panel.clip);
            panel.radius *= ratio;
        }
        backdrop
    }
}

pub(crate) struct Upscale {
    pub(crate) blit: Blit,
    pub(crate) sampler: wgpu::Sampler,
}

impl Upscale {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        Self {
            blit: Blit::new(device, format, "upscale scene"),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("render scale linear sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
        }
    }
}
