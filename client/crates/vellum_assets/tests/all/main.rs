//! The integration tests of `vellum_assets`, as one binary: each file under `tests/` used
//! to be a binary of its own, and every one of them linked the crate and its dependencies again
//! after each edit.

#[path = "../../../../test_scans.rs"]
mod test_scans;

mod cache_cap;
mod card_glyph_coverage;
mod faces;
mod frame;
mod glyphs;
mod leftovers;
mod light;
mod literal_glyphs;
mod packer;
