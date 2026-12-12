//! An instanced quad per menu surface. Only its box paint is replaced, so
//! text and icon records keep their normal atlas sampling and tree order.

use std::ops::Range;

use kit_base::paint::MenuSurface;
use kit_base::tokens::{color, size};
use kit_frame::frame::{Frame, LAYER_ELEMENTS, MenuFace, MenuPaint, StateBits};

use crate::draw::Draws;
use crate::enhanced::menu::Lighting;
use crate::pipeline::{DEPTH, Pipelines};

/// Clip bounds, face bounds, shape, state, colour, projection and contact light.
type Instance = [[f32; 4]; 7];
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
        let pipeline = pipeline(device, &shader, format, None, Pass::Baseline);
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
        let light = frame.menu_light.map_or([0.0; 3], |light| {
            [light.position.x, light.position.y, light.intensity]
        });
        // Popup children rise from the list surface. The list itself sits
        // above the page and casts onto any rows it overlaps.
        let mut seat = 0.0;
        for face in frame.menu_faces.iter().take(LAYER_ELEMENTS) {
            if matches!(face.material, MenuSurface::Panel | MenuSurface::Popup) {
                seat = 0.0;
            }
            self.instances.push(instance(face, display, light, seat));
            if face.material == MenuSurface::Popup {
                seat = face.elevation;
            }
        }
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&self.instances));
    }

    /// Project the whole stack in paint order for shadow and emission.
    pub(crate) fn stack(&self, pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline) {
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..6, 0..self.instances.len() as u32);
    }

    fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        indices: Range<usize>,
        width: u32,
        height: u32,
        lighting: Option<Lighting>,
    ) {
        let bytes = indices.start as u64 * STRIDE..indices.end as u64 * STRIDE;
        if let Some(lighting) = lighting {
            lighting.bind(pass);
        } else {
            pass.set_pipeline(&self.pipeline);
        }
        pass.set_vertex_buffer(0, self.buffer.slice(bytes));
        pass.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
        // The vertex shader clips the expanded quad to the original list.
        // Clear the scissor left by the preceding run of glyphs.
        pass.set_scissor_rect(0, 0, width, height);
        pass.draw(0..6, 0..indices.len() as u32);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pass {
    Baseline,
    Shadow,
    Emission,
    Lit,
}

/// All four passes use the same instance layout and rounded silhouette.
pub(crate) fn pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    layout: Option<&wgpu::PipelineLayout>,
    pass: Pass,
) -> wgpu::RenderPipeline {
    let (vertex, fragment) = match pass {
        Pass::Baseline => ("vs", "fs"),
        Pass::Shadow => ("project", "cast_shadow"),
        Pass::Emission => ("vs", "emit"),
        Pass::Lit => ("vs", "shade"),
    };
    let cast = pass == Pass::Shadow;
    let color = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    let targets: &[_] = if cast { &[] } else { &color };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fragment),
        layout,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vertex),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: STRIDE,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x4, 1 => Float32x4, 2 => Float32x4,
                    3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4,
                ],
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets,
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: (pass != Pass::Emission).then_some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(cast),
            depth_compare: Some(if cast {
                wgpu::CompareFunction::Less
            } else {
                wgpu::CompareFunction::Always
            }),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn instance(face: &MenuFace, display: [u32; 2], light: [f32; 3], seat: f32) -> Instance {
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
    // Only the last point of travel sinks below the resting height. Follow
    // the spring through release, even when a drag has canceled the press.
    let resting_height = match face.material {
        MenuSurface::Button => size::AMETHYST_BUTTON_DEPTH,
        MenuSurface::Field => size::AMETHYST_FIELD_DEPTH,
        MenuSurface::Panel | MenuSurface::Popup => 0.0,
    };
    let compression = (resting_height * face.opacity - face.elevation).clamp(0.0, 1.0);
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
            compression,
        ],
        [r, g, b, face.glint],
        [2.0 / width, -2.0 / height, -1.0, 1.0],
        [light[0], light[1], light[2], seat],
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
        lighting: Option<Lighting>,
    ) -> u32 {
        let records = |pass: &mut wgpu::RenderPass<'_>, range| {
            self.record_part(
                pass,
                range,
                |run| {
                    Some(
                        if let Some(lit) = lighting
                            && run.vfx
                        {
                            lit.vfx
                        } else {
                            &pipelines[run.pass as usize]
                        },
                    )
                },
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
        let mut parts = self.frame.menu_paint(range).peekable();
        while let Some(part) = parts.next() {
            match part {
                MenuPaint::Records(span) => calls += records(pass, span),
                MenuPaint::Face(face) => {
                    if index < menu.instances.len() {
                        let first = index;
                        while index + 1 < menu.instances.len()
                            && matches!(parts.peek(), Some(MenuPaint::Face(_)))
                        {
                            parts.next();
                            index += 1;
                        }
                        menu.draw(pass, first..index + 1, self.width, self.height, lighting);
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
