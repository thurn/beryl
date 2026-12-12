//! The client's renderer: draws a frame's draw list with wgpu, in the Baseline tier or, where the
//! device allows it, the Enhanced tier (docs/vellum-3d.md, "Rendering"). It is the only crate
//! that names `wgpu`.

mod atlas;
mod backdrop;
mod blit;
mod count;
mod draw;
mod enhanced;
mod faces;
mod faults;
mod gpu_timing;
mod inset;
mod menu;
mod mesh;
mod panel_blur;
mod pipeline;
mod renderer;
mod runs;
mod scale;
mod slots;
mod surface;
mod table_images;
mod target;

pub use atlas::ATLAS_PAGES;
pub use enhanced::SHADER as ENHANCED_SHADER;
pub use enhanced::vfx::SHADER as VFX_SHADER;
pub use faces::BACK_LAYER;
pub use faults::{FaultKind, GpuFault};
pub use gpu_timing::{GpuCompletion, GpuTimer};
pub use mesh::CARD_RADIUS;
pub use renderer::{Drawn, Limits, Renderer};
pub use surface::{DrawFailure, Native, Presented, Surface, TEST_LOSE_DEVICE};
pub use target::{Picture, Readback, Target, read_rgba_png, write_rgba_png};

/// The repository's lighting, `data/client/lighting.json`, for the unit tests.
#[cfg(test)]
fn test_lighting() -> kit_base::data::lighting::Lighting {
    let text = vellum_test_files::read_to_string("data/client/lighting.json")
        .expect("read the lighting tuning");
    kit_base::data::lighting::Lighting::parse(&text).expect("the repository's lighting")
}
