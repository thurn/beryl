//! The tabletop is resolved before the menu takes over its depth map and
//! bloom targets. The next frame clears both before sampling either again.

use super::Enhanced;
use crate::count::{self, FragmentCounter};
use crate::draw::Draws;
use crate::menu::{Menu, Pass, pipeline};

pub(super) struct Passes {
    cast: wgpu::RenderPipeline,
    emit: wgpu::RenderPipeline,
    shade: wgpu::RenderPipeline,
}

impl Passes {
    fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        lit: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Amethyst lighting"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("../menu.wgsl"), include_str!("menu.wgsl")).into(),
            ),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("menu bloom and key"),
            bind_group_layouts: &[Some(&super::bloom::layout(device)), Some(lit)],
            immediate_size: 0,
        });
        Self {
            cast: pipeline(device, &shader, format, None, Pass::Shadow),
            emit: pipeline(device, &shader, format, None, Pass::Emission),
            shade: pipeline(device, &shader, format, Some(&layout), Pass::Lit),
        }
    }

    fn shadows(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        menu: &Menu,
        map: &wgpu::TextureView,
        counter: Option<&FragmentCounter>,
    ) {
        let mut depth = super::depth_attachment(map);
        depth.depth_ops.as_mut().expect("depth attachment").store = wgpu::StoreOp::Store;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("menu shadow map"),
            color_attachments: &[],
            depth_stencil_attachment: Some(depth),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        count::begin(counter, &mut pass);
        menu.stack(&mut pass, &self.cast);
        count::end(counter, &mut pass);
    }
}

/// A face reads the filtered emission and the key's depth map. Foreground
/// records immediately switch back to their own pipelines and bindings.
#[derive(Clone, Copy)]
pub(crate) struct Lighting<'a> {
    shade: &'a wgpu::RenderPipeline,
    bloom: &'a wgpu::BindGroup,
    key: &'a wgpu::BindGroup,
    pub(crate) vfx: &'a wgpu::RenderPipeline,
}

impl Lighting<'_> {
    pub(crate) fn bind(self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(self.shade);
        pass.set_bind_group(0, self.bloom, &[]);
        pass.set_bind_group(1, self.key, &[]);
    }
}

impl Enhanced {
    pub(super) fn prepare_menu(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        menu: &Menu,
        counter: Option<&FragmentCounter>,
    ) -> u32 {
        let passes = self
            .menu
            .get_or_insert_with(|| Passes::new(device, self.format, &self.layout));
        passes.shadows(encoder, menu, &self.shadow.view, counter);
        1 + self.bloom.menu(encoder, menu, &passes.emit, counter)
    }

    pub(crate) fn menu_lighting(&self, draws: &Draws) -> Option<Lighting<'_>> {
        draws.menu?;
        Some(Lighting {
            shade: &self.menu.as_ref()?.shade,
            bloom: self.bloom.composite(),
            key: self.groups.get(draws.slot.index)?,
            vfx: self.vfx.layer(),
        })
    }
}
