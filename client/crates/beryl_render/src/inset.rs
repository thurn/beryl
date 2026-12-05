//! The sampled target and depth buffer for a nested scene.

use crate::blit::Blit;

pub(crate) struct Compositor {
    pub(crate) blit: Blit,
    pub(crate) depth: Option<(wgpu::TextureView, u32, u32)>,
}

impl Compositor {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        Self {
            blit: Blit::new(device, format, "scene inset"),
            depth: None,
        }
    }
}
