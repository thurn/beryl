//! A sampled color target cached at its raster size and drawn with a single triangle.

use kit_base::geometry::Rect;

use crate::count::{self, FragmentCounter};

pub(crate) struct Blit {
    pipeline: wgpu::RenderPipeline,
    target: Option<Sampled>,
    label: &'static str,
}

struct Sampled {
    view: wgpu::TextureView,
    binding: wgpu::BindGroup,
    size: [u32; 2],
}

impl Blit {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        label: &'static str,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            // This triangle also fills the viewport when the renderer composites an inset.
            source: wgpu::ShaderSource::Wgsl(include_str!("blit.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(format.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            target: None,
            label,
        }
    }

    pub(crate) fn discard_target(&mut self) {
        self.target = None;
    }

    pub(crate) fn target(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        size: [u32; 2],
        sampler: &wgpu::Sampler,
    ) -> wgpu::TextureView {
        if let Some(target) = &self.target
            && target.size == size
        {
            return target.view.clone();
        }
        let texture = crate::target::texture(
            device,
            format,
            size,
            self.label,
            wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(self.label),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        self.target = Some(Sampled {
            view: view.clone(),
            binding,
            size,
        });
        view
    }

    pub(crate) fn paint(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        viewport: Option<Rect>,
        counter: Option<&FragmentCounter>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(self.label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: if viewport.is_some() {
                        wgpu::LoadOp::Load
                    } else {
                        wgpu::LoadOp::Clear(wgpu::Color::BLACK)
                    },
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        if let Some(rect) = viewport {
            pass.set_viewport(rect.x, rect.y, rect.width, rect.height, 0.0, 1.0);
        }
        count::begin(counter, &mut pass);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(
            0,
            &self
                .target
                .as_ref()
                .expect("the blit source was drawn")
                .binding,
            &[],
        );
        pass.draw(0..3, 0..1);
        count::end(counter, &mut pass);
    }
}
