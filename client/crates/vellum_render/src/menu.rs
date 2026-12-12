//! An instanced quad per menu surface. Only its box paint is replaced, so
//! text and icon records keep their normal atlas sampling and tree order.

use std::ops::Range;

use kit_base::paint::MenuSurface;
use kit_base::tokens::color;
use kit_frame::frame::{Frame, LAYER_ELEMENTS, MenuFace, MenuPaint, StateBits};

use crate::draw::Draws;
use crate::pipeline::{DEPTH, Pipelines};

/// Clip bounds, face bounds, shape, light, base colour and display transform.
type Instance = [[f32; 4]; 6];
const STRIDE: u64 = size_of::<Instance>() as u64;

pub(crate) struct Menu {
    pipeline: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    instances: Vec<Instance>,
}

impl Menu {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Amethyst"),
            source: wgpu::ShaderSource::Wgsl(include_str!("menu.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Amethyst menu faces"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: STRIDE,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4, 1 => Float32x4, 2 => Float32x4,
                        3 => Float32x4, 4 => Float32x4, 5 => Float32x4,
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("menu face instances"),
            size: STRIDE * LAYER_ELEMENTS as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            buffer,
            instances: Vec::with_capacity(LAYER_ELEMENTS),
        }
    }

    pub(crate) fn write(&mut self, queue: &wgpu::Queue, frame: &Frame, display: [u32; 2]) {
        self.instances.clear();
        self.instances.extend(
            frame
                .menu_faces
                .iter()
                .take(LAYER_ELEMENTS)
                .map(|face| instance(face, display)),
        );
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&self.instances));
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, index: usize, width: u32, height: u32) {
        let start = index as u64 * STRIDE;
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.buffer.slice(start..start + STRIDE));
        pass.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
        // The vertex shader clips the expanded quad to the original list.
        // Clear the scissor left by the preceding run of glyphs.
        pass.set_scissor_rect(0, 0, width, height);
        pass.draw(0..6, 0..1);
    }
}

fn instance(face: &MenuFace, display: [u32; 2]) -> Instance {
    let [width, height] = display.map(|pixels| pixels as f32 / face.scale);
    let rect = face.rect;
    let clip = face.clip.map_or([0.0, 0.0, width, height], |clip| {
        [clip.x, clip.y, clip.x + clip.width, clip.y + clip.height]
    });
    let disabled = face.state.has(StateBits::DISABLED);
    let focused = face.focus_visible && !disabled;
    let selected = face.state.has(StateBits::SELECTED);
    let active = matches!(face.material, MenuSurface::Button | MenuSurface::Field)
        && !disabled
        && (focused || face.state.has(StateBits::HOVERED) || face.state.has(StateBits::HELD));
    let (kind, base) = match face.material {
        MenuSurface::Panel => (0.0, color::AMETHYST_PANEL),
        MenuSurface::Button => (1.0, color::AMETHYST_FIELD),
        MenuSurface::Field => (2.0, color::AMETHYST_FIELD),
        MenuSurface::Popup => (3.0, color::AMETHYST_PANEL),
    };
    let base = if selected || active {
        color::AMETHYST_SELECTION
    } else {
        base
    };
    let [r, g, b, _] = base.map(|channel| f32::from(channel) / 255.0);
    [
        clip,
        [rect.x, rect.y, rect.width, rect.height],
        [face.radius, face.elevation, kind, face.opacity],
        [
            f32::from(u8::from(active)),
            f32::from(u8::from(focused)),
            f32::from(u8::from(disabled)),
            f32::from(u8::from(selected)),
        ],
        [r, g, b, 1.0],
        [2.0 / width, -2.0 / height, -1.0, 1.0],
    ]
}

impl Draws<'_> {
    /// Split only the passes with menu surfaces. A popup face replaces its
    /// own records after the controls it covers and before its option text.
    pub(crate) fn record_menu(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipelines: &Pipelines,
        range: Range<u32>,
    ) -> u32 {
        let records = |pass: &mut wgpu::RenderPass<'_>, range| {
            self.record_part(
                pass,
                range,
                |run| Some(&pipelines[run.pass as usize]),
                (self.width, self.height),
            )
        };
        let Some(menu) = self.menu else {
            return records(pass, range);
        };
        let mut index = self
            .frame
            .menu_faces
            .partition_point(|face| face.paint.start < range.start);
        let mut calls = 0;
        for part in self.frame.menu_paint(range) {
            match part {
                MenuPaint::Records(span) => calls += records(pass, span),
                MenuPaint::Face(face) => {
                    if index < menu.instances.len() {
                        menu.draw(pass, index, self.width, self.height);
                        calls += 1;
                    } else {
                        calls += records(pass, face.paint.clone());
                    }
                    index += 1;
                }
            }
        }
        calls
    }
}
